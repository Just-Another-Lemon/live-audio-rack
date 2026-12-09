// Live Audio Rack virtual microphone: an AudioServerPlugIn for macOS.
//
// The driver publishes two devices that share one clock and one ring buffer:
//
//   "Live Audio Rack"         visible, input only.  Apps such as Google Meet pick it as a mic.
//   "Live Audio Rack Source"  hidden, output only.  Only the Live Audio Rack app writes to
//                             it; the app finds it with kAudioHardwarePropertyTranslateUIDToDevice.
//
// What the app writes to the source device comes out of the mic device. When nothing
// writes, the mic gives silence. Format: 1 channel, 32-bit float, 48 kHz.
//
// Written from the contract in <CoreAudio/AudioServerPlugIn.h>. The design follows the
// ideas described in docs/driver-study.md; no code is copied from other drivers.

#include <CoreAudio/AudioServerPlugIn.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>

#define EXPORT __attribute__((visibility("default")))

// ---------------------------------------------------------------------------------------------
// Fixed objects
// ---------------------------------------------------------------------------------------------

enum {
    kID_PlugIn = kAudioObjectPlugInObject, // 1
    kID_Mic = 2,
    kID_MicStream = 3,
    kID_Src = 4,
    kID_SrcStream = 5,
};

#define kSampleRate 48000.0
#define kChannels 1
#define kRingFrames 65536u           // 1.36 s at 48 kHz; must be a power of two
#define kZeroTimeStampPeriod 16384u  // frames between two clock anchor points
#define kClockDomain 0x4C41554Du     // 'LAUM': both devices share this clock

#define kManufacturer CFSTR("Live Audio Rack")
#define kMicName CFSTR("Live Audio Rack")
#define kMicUID CFSTR("LiveAudioRackMic_UID")
#define kSrcName CFSTR("Live Audio Rack Source")
#define kSrcUID CFSTR("LiveAudioRackSource_UID")
#define kModelUID CFSTR("LiveAudioRack_ModelUID")

typedef struct {
    AudioObjectID device;
    AudioObjectID stream;
    CFStringRef name;
    CFStringRef uid;
    UInt32 hidden;
    Boolean isInput; // true: the stream is an input stream (mic); false: output (source)
    int index;       // 0 = mic, 1 = source
} DeviceDesc;

static const DeviceDesc kDevices[2] = {
    { kID_Mic, kID_MicStream, NULL, NULL, 0, true, 0 },
    { kID_Src, kID_SrcStream, NULL, NULL, 1, false, 1 },
};

static CFStringRef dev_name(const DeviceDesc* d) { return d->index == 0 ? kMicName : kSrcName; }
static CFStringRef dev_uid(const DeviceDesc* d) { return d->index == 0 ? kMicUID : kSrcUID; }

static const DeviceDesc* device_for(AudioObjectID id) {
    if (id == kID_Mic) return &kDevices[0];
    if (id == kID_Src) return &kDevices[1];
    return NULL;
}

static const DeviceDesc* device_for_stream(AudioObjectID id) {
    if (id == kID_MicStream) return &kDevices[0];
    if (id == kID_SrcStream) return &kDevices[1];
    return NULL;
}

// ---------------------------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------------------------

static AudioServerPlugInHostRef gHost = NULL;
static UInt32 gRefCount = 0;
static pthread_mutex_t gStateMutex = PTHREAD_MUTEX_INITIALIZER;
static UInt32 gIOClients[2] = { 0, 0 };     // StartIO count per device
static Boolean gStreamActive[2] = { true, true };

// Clock. Both devices use the same anchor, so their sample times are on one time line.
static pthread_mutex_t gClockMutex = PTHREAD_MUTEX_INITIALIZER;
static Float64 gTicksPerFrame = 0.0;
static UInt64 gAnchorHostTime = 0;
static UInt64 gTimeStampCount = 0;

// Ring buffer, indexed by sample time modulo kRingFrames. Only the source device writes
// and only the mic device reads. A frame is valid when gRunStart <= t < gWriteEnd: that
// is the span the app has written without a gap since it last started.
static Float32 gRing[kRingFrames * kChannels];
static _Atomic UInt64 gWriteEnd = 0;
static _Atomic UInt64 gRunStart = 0;

// ---------------------------------------------------------------------------------------------
// Property values
// ---------------------------------------------------------------------------------------------

typedef struct {
    UInt32 size;     // bytes of the full value
    UInt32 elemSize; // 0 for a scalar; element size for an array (may be returned in part)
    union {
        UInt32 u32;
        Float64 f64;
        CFStringRef str;
        AudioObjectID ids[4];
        UInt32 u32s[2];
        AudioValueRange range;
        AudioStreamBasicDescription asbd;
        AudioStreamRangedDescription ranged;
        AudioChannelLayout layout;
    } v;
} PropValue;

static void set_u32(PropValue* p, UInt32 x) { p->size = sizeof(UInt32); p->elemSize = 0; p->v.u32 = x; }
static void set_f64(PropValue* p, Float64 x) { p->size = sizeof(Float64); p->elemSize = 0; p->v.f64 = x; }
static void set_str(PropValue* p, CFStringRef s) { p->size = sizeof(CFStringRef); p->elemSize = 0; p->v.str = s; }
static void set_ids(PropValue* p, const AudioObjectID* ids, UInt32 n) {
    p->size = n * (UInt32)sizeof(AudioObjectID);
    p->elemSize = sizeof(AudioObjectID);
    for (UInt32 i = 0; i < n; i++) p->v.ids[i] = ids[i];
}

static AudioStreamBasicDescription stream_format(void) {
    AudioStreamBasicDescription f;
    memset(&f, 0, sizeof f);
    f.mSampleRate = kSampleRate;
    f.mFormatID = kAudioFormatLinearPCM;
    f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagsNativeEndian | kAudioFormatFlagIsPacked;
    f.mBytesPerPacket = sizeof(Float32) * kChannels;
    f.mFramesPerPacket = 1;
    f.mBytesPerFrame = sizeof(Float32) * kChannels;
    f.mChannelsPerFrame = kChannels;
    f.mBitsPerChannel = 32;
    return f;
}

static Boolean scope_matches(const DeviceDesc* d, AudioObjectPropertyScope scope) {
    if (scope == kAudioObjectPropertyScopeGlobal) return true;
    return d->isInput ? scope == kAudioObjectPropertyScopeInput : scope == kAudioObjectPropertyScopeOutput;
}

// Fills `out` with the value of one property. Returns kAudioHardwareUnknownPropertyError if
// the object does not have the property. All the Has/Size/Get calls go through here, so the
// three always agree.
static OSStatus get_prop(AudioObjectID obj, const AudioObjectPropertyAddress* a, UInt32 qSize, const void* qData, PropValue* out) {
    memset(out, 0, sizeof *out);
    const DeviceDesc* d;

    if (obj == kID_PlugIn) {
        static const AudioObjectID devs[2] = { kID_Mic, kID_Src };
        switch (a->mSelector) {
        case kAudioObjectPropertyBaseClass: set_u32(out, kAudioObjectClassID); return 0;
        case kAudioObjectPropertyClass: set_u32(out, kAudioPlugInClassID); return 0;
        case kAudioObjectPropertyOwner: set_u32(out, kAudioObjectUnknown); return 0;
        case kAudioObjectPropertyManufacturer: set_str(out, kManufacturer); return 0;
        case kAudioObjectPropertyOwnedObjects:
        case kAudioPlugInPropertyDeviceList: set_ids(out, devs, 2); return 0;
        case kAudioPlugInPropertyBoxList: set_ids(out, devs, 0); return 0;
        case kAudioPlugInPropertyResourceBundle: set_str(out, CFSTR("")); return 0;
        case kAudioPlugInPropertyTranslateUIDToDevice: {
            AudioObjectID found = kAudioObjectUnknown;
            if (qSize == sizeof(CFStringRef) && qData != NULL) {
                CFStringRef uid = *(const CFStringRef*)qData;
                if (uid != NULL && CFEqual(uid, kMicUID)) found = kID_Mic;
                else if (uid != NULL && CFEqual(uid, kSrcUID)) found = kID_Src;
            }
            set_u32(out, found);
            return 0;
        }
        default: return kAudioHardwareUnknownPropertyError;
        }
    }

    if ((d = device_for(obj)) != NULL) {
        switch (a->mSelector) {
        case kAudioObjectPropertyBaseClass: set_u32(out, kAudioObjectClassID); return 0;
        case kAudioObjectPropertyClass: set_u32(out, kAudioDeviceClassID); return 0;
        case kAudioObjectPropertyOwner: set_u32(out, kID_PlugIn); return 0;
        case kAudioObjectPropertyName: set_str(out, dev_name(d)); return 0;
        case kAudioObjectPropertyManufacturer: set_str(out, kManufacturer); return 0;
        case kAudioObjectPropertyOwnedObjects:
        case kAudioDevicePropertyStreams:
            set_ids(out, &d->stream, scope_matches(d, a->mScope) ? 1 : 0);
            return 0;
        case kAudioObjectPropertyControlList: set_ids(out, NULL, 0); return 0;
        case kAudioDevicePropertyDeviceUID: set_str(out, dev_uid(d)); return 0;
        case kAudioDevicePropertyModelUID: set_str(out, kModelUID); return 0;
        case kAudioDevicePropertyTransportType: set_u32(out, kAudioDeviceTransportTypeVirtual); return 0;
        case kAudioDevicePropertyRelatedDevices: set_ids(out, &d->device, 1); return 0;
        case kAudioDevicePropertyClockDomain: set_u32(out, kClockDomain); return 0;
        case kAudioDevicePropertyDeviceIsAlive: set_u32(out, 1); return 0;
        case kAudioDevicePropertyDeviceIsRunning: {
            pthread_mutex_lock(&gStateMutex);
            UInt32 running = gIOClients[d->index] > 0;
            pthread_mutex_unlock(&gStateMutex);
            set_u32(out, running);
            return 0;
        }
        case kAudioDevicePropertyDeviceCanBeDefaultDevice: set_u32(out, d->isInput ? 1 : 0); return 0;
        case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice: set_u32(out, 0); return 0;
        case kAudioDevicePropertyLatency: set_u32(out, 0); return 0;
        case kAudioDevicePropertySafetyOffset: set_u32(out, 0); return 0;
        case kAudioDevicePropertyNominalSampleRate: set_f64(out, kSampleRate); return 0;
        case kAudioDevicePropertyAvailableNominalSampleRates:
            out->size = out->elemSize = sizeof(AudioValueRange);
            out->v.range.mMinimum = out->v.range.mMaximum = kSampleRate;
            return 0;
        case kAudioDevicePropertyIsHidden: set_u32(out, d->hidden); return 0;
        case kAudioDevicePropertyZeroTimeStampPeriod: set_u32(out, kZeroTimeStampPeriod); return 0;
        case kAudioDevicePropertyPreferredChannelsForStereo:
            out->size = 2 * sizeof(UInt32); out->elemSize = 0;
            out->v.u32s[0] = 1; out->v.u32s[1] = 1;
            return 0;
        case kAudioDevicePropertyPreferredChannelLayout:
            out->size = sizeof(AudioChannelLayout); out->elemSize = 0;
            out->v.layout.mChannelLayoutTag = kAudioChannelLayoutTag_UseChannelDescriptions;
            out->v.layout.mNumberChannelDescriptions = 1;
            out->v.layout.mChannelDescriptions[0].mChannelLabel = kAudioChannelLabel_Mono;
            return 0;
        default: return kAudioHardwareUnknownPropertyError;
        }
    }

    if ((d = device_for_stream(obj)) != NULL) {
        switch (a->mSelector) {
        case kAudioObjectPropertyBaseClass: set_u32(out, kAudioObjectClassID); return 0;
        case kAudioObjectPropertyClass: set_u32(out, kAudioStreamClassID); return 0;
        case kAudioObjectPropertyOwner: set_u32(out, d->device); return 0;
        case kAudioObjectPropertyOwnedObjects: set_ids(out, NULL, 0); return 0;
        case kAudioStreamPropertyIsActive: {
            pthread_mutex_lock(&gStateMutex);
            UInt32 active = gStreamActive[d->index];
            pthread_mutex_unlock(&gStateMutex);
            set_u32(out, active);
            return 0;
        }
        case kAudioStreamPropertyDirection: set_u32(out, d->isInput ? 1 : 0); return 0;
        case kAudioStreamPropertyTerminalType:
            set_u32(out, d->isInput ? kAudioStreamTerminalTypeMicrophone : kAudioStreamTerminalTypeSpeaker);
            return 0;
        case kAudioStreamPropertyStartingChannel: set_u32(out, 1); return 0;
        case kAudioStreamPropertyLatency: set_u32(out, 0); return 0;
        case kAudioStreamPropertyVirtualFormat:
        case kAudioStreamPropertyPhysicalFormat:
            out->size = sizeof(AudioStreamBasicDescription); out->elemSize = 0;
            out->v.asbd = stream_format();
            return 0;
        case kAudioStreamPropertyAvailableVirtualFormats:
        case kAudioStreamPropertyAvailablePhysicalFormats:
            out->size = out->elemSize = sizeof(AudioStreamRangedDescription);
            out->v.ranged.mFormat = stream_format();
            out->v.ranged.mSampleRateRange.mMinimum = kSampleRate;
            out->v.ranged.mSampleRateRange.mMaximum = kSampleRate;
            return 0;
        default: return kAudioHardwareUnknownPropertyError;
        }
    }

    return kAudioHardwareBadObjectError;
}

// ---------------------------------------------------------------------------------------------
// Driver interface
// ---------------------------------------------------------------------------------------------

static AudioServerPlugInDriverInterface gInterface;
static AudioServerPlugInDriverInterface* gInterfacePtr = &gInterface;
static AudioServerPlugInDriverRef gDriverRef = &gInterfacePtr;

#define CHECK_DRIVER(drv) do { if ((drv) != gDriverRef) return kAudioHardwareBadObjectError; } while (0)

static HRESULT LA_QueryInterface(void* inDriver, REFIID inUUID, LPVOID* outInterface) {
    if (inDriver != gDriverRef) return kAudioHardwareBadObjectError;
    if (outInterface == NULL) return kAudioHardwareIllegalOperationError;
    CFUUIDRef req = CFUUIDCreateFromUUIDBytes(NULL, inUUID);
    if (req == NULL) return kAudioHardwareIllegalOperationError;
    HRESULT result = E_NOINTERFACE;
    if (CFEqual(req, IUnknownUUID) || CFEqual(req, kAudioServerPlugInDriverInterfaceUUID)) {
        pthread_mutex_lock(&gStateMutex);
        gRefCount++;
        pthread_mutex_unlock(&gStateMutex);
        *outInterface = gDriverRef;
        result = 0;
    }
    CFRelease(req);
    return result;
}

static ULONG LA_AddRef(void* inDriver) {
    if (inDriver != gDriverRef) return 0;
    pthread_mutex_lock(&gStateMutex);
    if (gRefCount < UINT32_MAX) gRefCount++;
    ULONG r = gRefCount;
    pthread_mutex_unlock(&gStateMutex);
    return r;
}

static ULONG LA_Release(void* inDriver) {
    if (inDriver != gDriverRef) return 0;
    pthread_mutex_lock(&gStateMutex);
    if (gRefCount > 0) gRefCount--; // the host never unloads a driver, so nothing is freed
    ULONG r = gRefCount;
    pthread_mutex_unlock(&gStateMutex);
    return r;
}

static OSStatus LA_Initialize(AudioServerPlugInDriverRef inDriver, AudioServerPlugInHostRef inHost) {
    CHECK_DRIVER(inDriver);
    gHost = inHost;
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    Float64 ticksPerSecond = 1.0e9 * (Float64)tb.denom / (Float64)tb.numer;
    gTicksPerFrame = ticksPerSecond / kSampleRate;
    return 0;
}

static OSStatus LA_CreateDevice(AudioServerPlugInDriverRef inDriver, CFDictionaryRef inDescription,
                                const AudioServerPlugInClientInfo* inClientInfo, AudioObjectID* outDeviceObjectID) {
    (void)inDescription; (void)inClientInfo; (void)outDeviceObjectID;
    CHECK_DRIVER(inDriver);
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus LA_DestroyDevice(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID) {
    (void)inDeviceObjectID;
    CHECK_DRIVER(inDriver);
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus LA_AddDeviceClient(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                   const AudioServerPlugInClientInfo* inClientInfo) {
    (void)inClientInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static OSStatus LA_RemoveDeviceClient(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                      const AudioServerPlugInClientInfo* inClientInfo) {
    (void)inClientInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static OSStatus LA_PerformDeviceConfigurationChange(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                                    UInt64 inChangeAction, void* inChangeInfo) {
    (void)inChangeAction; (void)inChangeInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static OSStatus LA_AbortDeviceConfigurationChange(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                                  UInt64 inChangeAction, void* inChangeInfo) {
    (void)inChangeAction; (void)inChangeInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static Boolean LA_HasProperty(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID, pid_t inClientProcessID,
                              const AudioObjectPropertyAddress* inAddress) {
    (void)inClientProcessID;
    if (inDriver != gDriverRef || inAddress == NULL) return false;
    PropValue v;
    return get_prop(inObjectID, inAddress, 0, NULL, &v) == 0;
}

static OSStatus LA_IsPropertySettable(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID, pid_t inClientProcessID,
                                      const AudioObjectPropertyAddress* inAddress, Boolean* outIsSettable) {
    (void)inClientProcessID;
    CHECK_DRIVER(inDriver);
    if (inAddress == NULL || outIsSettable == NULL) return kAudioHardwareIllegalOperationError;
    PropValue v;
    OSStatus err = get_prop(inObjectID, inAddress, 0, NULL, &v);
    if (err) return err;
    // Only stream activation can change. The format and sample rate are fixed; a request to
    // set them to the value they already have is accepted in SetPropertyData.
    *outIsSettable = device_for_stream(inObjectID) != NULL && inAddress->mSelector == kAudioStreamPropertyIsActive;
    return 0;
}

static OSStatus LA_GetPropertyDataSize(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID, pid_t inClientProcessID,
                                       const AudioObjectPropertyAddress* inAddress, UInt32 inQualifierDataSize,
                                       const void* inQualifierData, UInt32* outDataSize) {
    (void)inClientProcessID;
    CHECK_DRIVER(inDriver);
    if (inAddress == NULL || outDataSize == NULL) return kAudioHardwareIllegalOperationError;
    PropValue v;
    OSStatus err = get_prop(inObjectID, inAddress, inQualifierDataSize, inQualifierData, &v);
    if (err) return err;
    *outDataSize = v.size;
    return 0;
}

static OSStatus LA_GetPropertyData(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID, pid_t inClientProcessID,
                                   const AudioObjectPropertyAddress* inAddress, UInt32 inQualifierDataSize,
                                   const void* inQualifierData, UInt32 inDataSize, UInt32* outDataSize, void* outData) {
    (void)inClientProcessID;
    CHECK_DRIVER(inDriver);
    if (inAddress == NULL || outDataSize == NULL || outData == NULL) return kAudioHardwareIllegalOperationError;
    PropValue v;
    OSStatus err = get_prop(inObjectID, inAddress, inQualifierDataSize, inQualifierData, &v);
    if (err) return err;
    UInt32 n = v.size;
    if (inDataSize < v.size) {
        if (v.elemSize == 0) return kAudioHardwareBadPropertySizeError;
        n = (inDataSize / v.elemSize) * v.elemSize; // a list may be returned in part
    }
    memcpy(outData, &v.v, n);
    *outDataSize = n;
    return 0;
}

static OSStatus LA_SetPropertyData(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID, pid_t inClientProcessID,
                                   const AudioObjectPropertyAddress* inAddress, UInt32 inQualifierDataSize,
                                   const void* inQualifierData, UInt32 inDataSize, const void* inData) {
    (void)inClientProcessID; (void)inQualifierDataSize; (void)inQualifierData;
    CHECK_DRIVER(inDriver);
    if (inAddress == NULL || inData == NULL) return kAudioHardwareIllegalOperationError;
    PropValue v;
    OSStatus err = get_prop(inObjectID, inAddress, 0, NULL, &v);
    if (err) return err;

    const DeviceDesc* s = device_for_stream(inObjectID);
    switch (inAddress->mSelector) {
    case kAudioStreamPropertyIsActive: {
        if (s == NULL) break;
        if (inDataSize != sizeof(UInt32)) return kAudioHardwareBadPropertySizeError;
        Boolean active = *(const UInt32*)inData != 0;
        Boolean changed;
        pthread_mutex_lock(&gStateMutex);
        changed = gStreamActive[s->index] != active;
        gStreamActive[s->index] = active;
        pthread_mutex_unlock(&gStateMutex);
        if (changed && gHost != NULL) {
            AudioObjectPropertyAddress addr = { kAudioStreamPropertyIsActive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain };
            gHost->PropertiesChanged(gHost, inObjectID, 1, &addr);
        }
        return 0;
    }
    case kAudioDevicePropertyNominalSampleRate:
        if (inDataSize != sizeof(Float64)) return kAudioHardwareBadPropertySizeError;
        return *(const Float64*)inData == kSampleRate ? 0 : kAudioDeviceUnsupportedFormatError;
    case kAudioStreamPropertyVirtualFormat:
    case kAudioStreamPropertyPhysicalFormat: {
        if (inDataSize != sizeof(AudioStreamBasicDescription)) return kAudioHardwareBadPropertySizeError;
        const AudioStreamBasicDescription* f = (const AudioStreamBasicDescription*)inData;
        AudioStreamBasicDescription ours = stream_format();
        Boolean same = f->mSampleRate == ours.mSampleRate && f->mFormatID == ours.mFormatID &&
                       f->mChannelsPerFrame == ours.mChannelsPerFrame && f->mBitsPerChannel == ours.mBitsPerChannel;
        return same ? 0 : kAudioDeviceUnsupportedFormatError;
    }
    default: break;
    }
    return kAudioHardwareUnsupportedOperationError;
}

// ---------------------------------------------------------------------------------------------
// IO
// ---------------------------------------------------------------------------------------------

static OSStatus LA_StartIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inClientID;
    CHECK_DRIVER(inDriver);
    const DeviceDesc* d = device_for(inDeviceObjectID);
    if (d == NULL) return kAudioHardwareBadObjectError;
    pthread_mutex_lock(&gStateMutex);
    if (gIOClients[d->index] == UINT32_MAX) {
        pthread_mutex_unlock(&gStateMutex);
        return kAudioHardwareIllegalOperationError;
    }
    Boolean firstOverall = gIOClients[0] == 0 && gIOClients[1] == 0;
    gIOClients[d->index]++;
    if (firstOverall) {
        // The shared clock starts from sample time 0; no data is valid yet.
        pthread_mutex_lock(&gClockMutex);
        gAnchorHostTime = mach_absolute_time();
        gTimeStampCount = 0;
        pthread_mutex_unlock(&gClockMutex);
        atomic_store(&gWriteEnd, 0);
        atomic_store(&gRunStart, 0);
    }
    pthread_mutex_unlock(&gStateMutex);
    return 0;
}

static OSStatus LA_StopIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inClientID;
    CHECK_DRIVER(inDriver);
    const DeviceDesc* d = device_for(inDeviceObjectID);
    if (d == NULL) return kAudioHardwareBadObjectError;
    pthread_mutex_lock(&gStateMutex);
    OSStatus err = 0;
    if (gIOClients[d->index] == 0) err = kAudioHardwareIllegalOperationError;
    else gIOClients[d->index]--;
    pthread_mutex_unlock(&gStateMutex);
    return err;
}

static OSStatus LA_GetZeroTimeStamp(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID,
                                    Float64* outSampleTime, UInt64* outHostTime, UInt64* outSeed) {
    (void)inClientID;
    CHECK_DRIVER(inDriver);
    if (device_for(inDeviceObjectID) == NULL) return kAudioHardwareBadObjectError;
    pthread_mutex_lock(&gClockMutex);
    Float64 ticksPerPeriod = gTicksPerFrame * (Float64)kZeroTimeStampPeriod;
    UInt64 now = mach_absolute_time();
    // Step to the newest anchor point that has passed. Computing from the anchor each time
    // (instead of adding up periods) keeps rounding errors from building up.
    while (gAnchorHostTime + (UInt64)((Float64)(gTimeStampCount + 1) * ticksPerPeriod) <= now) {
        gTimeStampCount++;
    }
    *outSampleTime = (Float64)(gTimeStampCount * kZeroTimeStampPeriod);
    *outHostTime = gAnchorHostTime + (UInt64)((Float64)gTimeStampCount * ticksPerPeriod);
    *outSeed = 1;
    pthread_mutex_unlock(&gClockMutex);
    return 0;
}

static OSStatus LA_WillDoIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID,
                                     UInt32 inOperationID, Boolean* outWillDo, Boolean* outWillDoInPlace) {
    (void)inClientID;
    CHECK_DRIVER(inDriver);
    const DeviceDesc* d = device_for(inDeviceObjectID);
    if (d == NULL) return kAudioHardwareBadObjectError;
    Boolean willDo = (d->isInput && inOperationID == kAudioServerPlugInIOOperationReadInput) ||
                     (!d->isInput && inOperationID == kAudioServerPlugInIOOperationWriteMix);
    if (outWillDo) *outWillDo = willDo;
    if (outWillDoInPlace) *outWillDoInPlace = true;
    return 0;
}

static OSStatus LA_BeginIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID,
                                    UInt32 inOperationID, UInt32 inIOBufferFrameSize, const AudioServerPlugInIOCycleInfo* inIOCycleInfo) {
    (void)inClientID; (void)inOperationID; (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static OSStatus LA_DoIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, AudioObjectID inStreamObjectID,
                                 UInt32 inClientID, UInt32 inOperationID, UInt32 inIOBufferFrameSize,
                                 const AudioServerPlugInIOCycleInfo* inIOCycleInfo, void* ioMainBuffer, void* ioSecondaryBuffer) {
    (void)inClientID; (void)ioSecondaryBuffer;
    CHECK_DRIVER(inDriver);
    const DeviceDesc* d = device_for(inDeviceObjectID);
    if (d == NULL || inStreamObjectID != d->stream) return kAudioHardwareBadObjectError;
    if (ioMainBuffer == NULL || inIOCycleInfo == NULL) return kAudioHardwareIllegalOperationError;
    Float32* buf = (Float32*)ioMainBuffer;
    UInt32 n = inIOBufferFrameSize;

    if (d->isInput && inOperationID == kAudioServerPlugInIOOperationReadInput) {
        UInt64 t0 = (UInt64)inIOCycleInfo->mInputTime.mSampleTime;
        UInt64 start = atomic_load(&gRunStart);
        UInt64 end = atomic_load(&gWriteEnd);
        for (UInt32 i = 0; i < n; i++) {
            UInt64 t = t0 + i;
            // Frames the app has not written (yet, or since a gap) are silence.
            Boolean valid = t >= start && t < end && end - t <= kRingFrames;
            for (UInt32 c = 0; c < kChannels; c++) {
                buf[i * kChannels + c] = valid ? gRing[(t & (kRingFrames - 1)) * kChannels + c] : 0.0f;
            }
        }
        return 0;
    }

    if (!d->isInput && inOperationID == kAudioServerPlugInIOOperationWriteMix) {
        UInt64 t0 = (UInt64)inIOCycleInfo->mOutputTime.mSampleTime;
        if (n > kRingFrames) n = kRingFrames;
        for (UInt32 i = 0; i < n; i++) {
            UInt64 t = t0 + i;
            for (UInt32 c = 0; c < kChannels; c++) {
                gRing[(t & (kRingFrames - 1)) * kChannels + c] = buf[i * kChannels + c];
            }
        }
        // A write that does not continue the previous one starts a new valid span.
        if (t0 != atomic_load(&gWriteEnd)) atomic_store(&gRunStart, t0);
        atomic_store(&gWriteEnd, t0 + n);
        return 0;
    }

    return 0;
}

static OSStatus LA_EndIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID,
                                  UInt32 inOperationID, UInt32 inIOBufferFrameSize, const AudioServerPlugInIOCycleInfo* inIOCycleInfo) {
    (void)inClientID; (void)inOperationID; (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    CHECK_DRIVER(inDriver);
    return device_for(inDeviceObjectID) ? 0 : kAudioHardwareBadObjectError;
}

static AudioServerPlugInDriverInterface gInterface = {
    NULL,
    LA_QueryInterface,
    LA_AddRef,
    LA_Release,
    LA_Initialize,
    LA_CreateDevice,
    LA_DestroyDevice,
    LA_AddDeviceClient,
    LA_RemoveDeviceClient,
    LA_PerformDeviceConfigurationChange,
    LA_AbortDeviceConfigurationChange,
    LA_HasProperty,
    LA_IsPropertySettable,
    LA_GetPropertyDataSize,
    LA_GetPropertyData,
    LA_SetPropertyData,
    LA_StartIO,
    LA_StopIO,
    LA_GetZeroTimeStamp,
    LA_WillDoIOOperation,
    LA_BeginIOOperation,
    LA_DoIOOperation,
    LA_EndIOOperation,
};

// CFPlugIn factory, named in Info.plist under CFPlugInFactories.
EXPORT void* LiveAudioRack_Create(CFAllocatorRef inAllocator, CFUUIDRef inRequestedTypeUUID) {
    (void)inAllocator;
    if (CFEqual(inRequestedTypeUUID, kAudioServerPlugInTypeUUID)) return gDriverRef;
    return NULL;
}
