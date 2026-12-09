// Loads dist/LiveAudioRack.driver through CFPlugIn, the same way coreaudiod does, with a fake
// host, and checks the properties and the audio path. No root, no coreaudiod restart.
//   ./scripts/build-driver.sh && clang -framework CoreFoundation -framework CoreAudio \
//       -o dist/test_driver driver/test_driver.c && dist/test_driver dist/LiveAudioRack.driver

#include <CoreAudio/AudioServerPlugIn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static int failures = 0;
#define CHECK(cond, ...) do { if (!(cond)) { failures++; printf("FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } } while (0)

static OSStatus host_props_changed(AudioServerPlugInHostRef h, AudioObjectID o, UInt32 n, const AudioObjectPropertyAddress* a) { (void)h; (void)o; (void)n; (void)a; return 0; }
static OSStatus host_copy(AudioServerPlugInHostRef h, CFStringRef k, CFPropertyListRef* d) { (void)h; (void)k; *d = NULL; return 0; }
static OSStatus host_write(AudioServerPlugInHostRef h, CFStringRef k, CFPropertyListRef d) { (void)h; (void)k; (void)d; return 0; }
static OSStatus host_delete(AudioServerPlugInHostRef h, CFStringRef k) { (void)h; (void)k; return 0; }
static OSStatus host_request(AudioServerPlugInHostRef h, AudioObjectID o, UInt64 a, void* i) { (void)h; (void)o; (void)a; (void)i; return 0; }
static AudioServerPlugInHostInterface gHost = { host_props_changed, host_copy, host_write, host_delete, host_request };

static AudioServerPlugInDriverRef D;
#define DRV (*D)

static UInt32 get_u32(AudioObjectID o, AudioObjectPropertySelector s, AudioObjectPropertyScope sc) {
    AudioObjectPropertyAddress a = { s, sc, kAudioObjectPropertyElementMain };
    UInt32 v = 0xDEADBEEF, sz = 0;
    OSStatus e = DRV->GetPropertyData(D, o, 0, &a, 0, NULL, sizeof v, &sz, &v);
    CHECK(e == 0 && sz == 4, "u32 prop '%.4s' on %u: err %d size %u", (char*)&s, o, (int)e, sz);
    return v;
}

static int cfstr_is(AudioObjectID o, AudioObjectPropertySelector s, const char* want) {
    AudioObjectPropertyAddress a = { s, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
    CFStringRef v = NULL; UInt32 sz = 0;
    if (DRV->GetPropertyData(D, o, 0, &a, 0, NULL, sizeof v, &sz, &v) != 0 || v == NULL) return 0;
    char buf[128];
    CFStringGetCString(v, buf, sizeof buf, kCFStringEncodingUTF8);
    return strcmp(buf, want) == 0;
}

static UInt32 get_list(AudioObjectID o, AudioObjectPropertySelector s, AudioObjectPropertyScope sc, AudioObjectID* out, UInt32 cap) {
    AudioObjectPropertyAddress a = { s, sc, kAudioObjectPropertyElementMain };
    UInt32 sz = 0;
    CHECK(DRV->GetPropertyDataSize(D, o, 0, &a, 0, NULL, &sz) == 0, "size of list '%.4s'", (char*)&s);
    UInt32 got = 0;
    CHECK(DRV->GetPropertyData(D, o, 0, &a, 0, NULL, cap * 4, &got, out) == 0, "list '%.4s'", (char*)&s);
    CHECK(got == sz || got == cap * 4, "list size mismatch");
    return got / 4;
}

static void io(AudioObjectID dev, AudioObjectID stream, UInt32 op, Float64 t, Float32* buf, UInt32 n) {
    AudioServerPlugInIOCycleInfo ci;
    memset(&ci, 0, sizeof ci);
    ci.mInputTime.mSampleTime = t;
    ci.mOutputTime.mSampleTime = t;
    CHECK(DRV->BeginIOOperation(D, dev, 1, op, n, &ci) == 0, "begin");
    CHECK(DRV->DoIOOperation(D, dev, stream, 1, op, n, &ci, buf, NULL) == 0, "do io");
    CHECK(DRV->EndIOOperation(D, dev, 1, op, n, &ci) == 0, "end");
}

int main(int argc, char** argv) {
    const char* path = argc > 1 ? argv[1] : "dist/LiveAudioRack.driver";
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(NULL, (const UInt8*)path, (CFIndex)strlen(path), true);
    CFPlugInRef plugin = CFPlugInCreate(NULL, url);
    if (!plugin) { printf("FAIL: cannot load %s\n", path); return 1; }
    CFArrayRef factories = CFPlugInFindFactoriesForPlugInTypeInPlugIn(kAudioServerPlugInTypeUUID, plugin);
    if (!factories || CFArrayGetCount(factories) != 1) { printf("FAIL: expected one factory\n"); return 1; }
    IUnknownVTbl** unk = CFPlugInInstanceCreate(NULL, (CFUUIDRef)CFArrayGetValueAtIndex(factories, 0), kAudioServerPlugInTypeUUID);
    if (!unk) { printf("FAIL: factory returned NULL\n"); return 1; }
    CHECK((*unk)->QueryInterface(unk, CFUUIDGetUUIDBytes(kAudioServerPlugInDriverInterfaceUUID), (LPVOID*)&D) == 0, "QueryInterface");
    CHECK(DRV->Initialize(D, &gHost) == 0, "Initialize");

    // Object tree
    AudioObjectID ids[8];
    UInt32 n = get_list(kAudioObjectPlugInObject, kAudioPlugInPropertyDeviceList, kAudioObjectPropertyScopeGlobal, ids, 8);
    CHECK(n == 2, "device count %u", n);
    AudioObjectID mic = ids[0], src = ids[1];
    CHECK(cfstr_is(mic, kAudioObjectPropertyName, "Live Audio Rack"), "mic name");
    CHECK(cfstr_is(src, kAudioObjectPropertyName, "Live Audio Rack Source"), "source name");
    CHECK(cfstr_is(mic, kAudioDevicePropertyDeviceUID, "LiveAudioRackMic_UID"), "mic uid");
    CHECK(cfstr_is(src, kAudioDevicePropertyDeviceUID, "LiveAudioRackSource_UID"), "source uid");
    CHECK(get_u32(mic, kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal) == 0, "mic visible");
    CHECK(get_u32(src, kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal) == 1, "source hidden");
    CHECK(get_u32(mic, kAudioObjectPropertyClass, kAudioObjectPropertyScopeGlobal) == kAudioDeviceClassID, "mic class");

    // UID lookup, as the app will do it
    {
        AudioObjectPropertyAddress a = { kAudioPlugInPropertyTranslateUIDToDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
        CFStringRef uid = CFSTR("LiveAudioRackSource_UID");
        AudioObjectID found = 0; UInt32 sz = 0;
        CHECK(DRV->GetPropertyData(D, kAudioObjectPlugInObject, 0, &a, sizeof uid, &uid, sizeof found, &sz, &found) == 0 && found == src, "translate uid");
        uid = CFSTR("nope");
        DRV->GetPropertyData(D, kAudioObjectPlugInObject, 0, &a, sizeof uid, &uid, sizeof found, &sz, &found);
        CHECK(found == kAudioObjectUnknown, "unknown uid");
    }

    // Streams: the mic has one input stream and no output; the source the other way round.
    AudioObjectID ms[2], ss[2];
    CHECK(get_list(mic, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput, ms, 2) == 1, "mic input streams");
    CHECK(get_list(mic, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, ss, 2) == 0, "mic no output streams");
    CHECK(get_list(src, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, ss, 2) == 1, "source output streams");
    CHECK(get_list(src, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput, ms + 1, 1) == 0, "source no input streams");
    CHECK(get_u32(ms[0], kAudioStreamPropertyDirection, kAudioObjectPropertyScopeGlobal) == 1, "mic stream is input");
    CHECK(get_u32(ss[0], kAudioStreamPropertyDirection, kAudioObjectPropertyScopeGlobal) == 0, "source stream is output");
    {
        AudioObjectPropertyAddress a = { kAudioStreamPropertyVirtualFormat, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
        AudioStreamBasicDescription f; UInt32 sz = 0;
        CHECK(DRV->GetPropertyData(D, ms[0], 0, &a, 0, NULL, sizeof f, &sz, &f) == 0, "format");
        CHECK(f.mSampleRate == 48000 && f.mChannelsPerFrame == 1 && f.mBitsPerChannel == 32, "format values");
        // A too-small buffer for a scalar must be refused, not truncated.
        CHECK(DRV->GetPropertyData(D, ms[0], 0, &a, 0, NULL, 8, &sz, &f) == kAudioHardwareBadPropertySizeError, "short buffer refused");
    }
    {
        AudioObjectPropertyAddress a = { kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
        Boolean settable = true;
        CHECK(DRV->HasProperty(D, mic, 0, &a), "has sample rate");
        CHECK(DRV->IsPropertySettable(D, mic, 0, &a, &settable) == 0 && !settable, "rate not settable");
        a.mSelector = 'zzzz';
        CHECK(!DRV->HasProperty(D, mic, 0, &a), "unknown property");
    }

    // IO: write a sine to the source, read it back from the mic at the same sample times.
    CHECK(DRV->StartIO(D, src, 1) == 0, "start source");
    CHECK(DRV->StartIO(D, mic, 2) == 0, "start mic");
    CHECK(get_u32(mic, kAudioDevicePropertyDeviceIsRunning, kAudioObjectPropertyScopeGlobal) == 1, "running");
    Boolean will = false, inplace = false;
    DRV->WillDoIOOperation(D, mic, 2, kAudioServerPlugInIOOperationReadInput, &will, &inplace);
    CHECK(will, "mic reads input");
    DRV->WillDoIOOperation(D, mic, 2, kAudioServerPlugInIOOperationWriteMix, &will, &inplace);
    CHECK(!will, "mic does not write");
    DRV->WillDoIOOperation(D, src, 1, kAudioServerPlugInIOOperationWriteMix, &will, &inplace);
    CHECK(will, "source writes");

    enum { B = 512 };
    Float32 w[B], r[B];
    for (int i = 0; i < B; i++) r[i] = 9;
    io(mic, ms[0], kAudioServerPlugInIOOperationReadInput, 0, r, B);
    int silent = 1;
    for (int i = 0; i < B; i++) if (r[i] != 0) silent = 0;
    CHECK(silent, "silence before anything is written");

    double maxErr = 0;
    for (int blk = 0; blk < 300; blk++) { // 300 * 512 frames: wraps the 65536-frame ring twice
        Float64 t = blk * B;
        for (int i = 0; i < B; i++) w[i] = (Float32)sin(2 * M_PI * 440 * (t + i) / 48000.0);
        io(src, ss[0], kAudioServerPlugInIOOperationWriteMix, t, w, B);
        if (blk >= 2) { // read two blocks behind, as the host would with a safety offset
            Float64 rt = (blk - 2) * B;
            io(mic, ms[0], kAudioServerPlugInIOOperationReadInput, rt, r, B);
            for (int i = 0; i < B; i++) {
                double want = sin(2 * M_PI * 440 * (rt + i) / 48000.0);
                if (fabs(r[i] - want) > maxErr) maxErr = fabs(r[i] - want);
            }
        }
    }
    CHECK(maxErr < 1e-6, "sine round trip, max error %g", maxErr);

    // Reading ahead of the writer gives silence, not stale ring data.
    io(mic, ms[0], kAudioServerPlugInIOOperationReadInput, 300 * B + 4096, r, B);
    silent = 1;
    for (int i = 0; i < B; i++) if (r[i] != 0) silent = 0;
    CHECK(silent, "silence ahead of the writer");

    // After the app stops writing, a read far later (more than one ring) is silent too.
    io(mic, ms[0], kAudioServerPlugInIOOperationReadInput, 300 * B + 70000, r, B);
    silent = 1;
    for (int i = 0; i < B; i++) if (r[i] != 0) silent = 0;
    CHECK(silent, "silence after a long pause");

    // Clock: the zero time stamp moves forward in whole periods.
    {
        Float64 st; UInt64 ht, seed;
        CHECK(DRV->GetZeroTimeStamp(D, mic, 2, &st, &ht, &seed) == 0, "zts");
        CHECK(fmod(st, 16384) == 0, "zts on a period boundary");
        usleep(400000); // 0.4 s = 19200 frames > one period
        Float64 st2; UInt64 ht2;
        DRV->GetZeroTimeStamp(D, src, 1, &st2, &ht2, &seed);
        CHECK(st2 > st && ht2 > ht, "zts advances (%f -> %f)", st, st2);
    }

    CHECK(DRV->StopIO(D, mic, 2) == 0, "stop mic");
    CHECK(DRV->StopIO(D, src, 1) == 0, "stop source");
    CHECK(DRV->StopIO(D, src, 1) == kAudioHardwareIllegalOperationError, "extra stop refused");

    printf(failures ? "%d FAILED\n" : "all driver checks passed\n", failures);
    return failures ? 1 : 0;
}
