// Independent Windows SDK observer: same MF mono PCM16 type, no sample payload access.
#define NOMINMAX
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mmreg.h>
#include <wrl/client.h>
#include <cstdint>
#include <cstdio>
#include <stdexcept>
#include <algorithm>
#include <limits>
using Microsoft::WRL::ComPtr;
static void check(HRESULT hr,const char* op) {
    if(FAILED(hr)) {
        std::fprintf(stderr,"MF_MONO_OBSERVER_ERROR op=%s hr=0x%08lx\n",op,static_cast<unsigned long>(hr));
        throw std::runtime_error(op);
    }
}
static void require(bool b,const char* message) {
    if(!b) throw std::runtime_error(message);
}
struct Runtime {
    bool com=false,mf=false;
    Runtime() {
        check(CoInitializeEx(nullptr,COINIT_MULTITHREADED),"CoInitializeEx");com=true;
        try { check(MFStartup(0x00020070,0),"MFStartup"); mf=true; }
        catch(...) { CoUninitialize();com=false;throw; }
    }
    ~Runtime() {
        if(mf) MFShutdown();
        if(com) CoUninitialize();
    }
};
static void verify_type(IMFSourceReader* reader) {
    ComPtr<IMFMediaType> type;
    check(reader->GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM,&type),"GetCurrentMediaType");
    WAVEFORMATEX* wave=nullptr; UINT32 size=0;
    HRESULT hr=MFCreateWaveFormatExFromMFMediaType(type.Get(),&wave,&size,0);
    bool good=false;
    if(SUCCEEDED(hr)&&wave&&size>=18&&size<=40) {
        bool pcm=wave->wFormatTag==WAVE_FORMAT_PCM;
        if(wave->wFormatTag==WAVE_FORMAT_EXTENSIBLE&&size>=40&&wave->cbSize>=22) {
            const auto* ext=reinterpret_cast<const WAVEFORMATEXTENSIBLE*>(wave);
            pcm=ext->Samples.wValidBitsPerSample==16&&IsEqualGUID(ext->SubFormat,MFAudioFormat_PCM);
        }
        good=pcm&&wave->nChannels==1&&wave->nSamplesPerSec==44100
            &&wave->nAvgBytesPerSec==88200&&wave->nBlockAlign==2&&wave->wBitsPerSample==16;
    }
    if(wave) CoTaskMemFree(wave);
    check(hr,"MFCreateWaveFormatExFromMFMediaType");
    require(good,"Wrong actual mono PCM16 type");
}
int wmain(int argc,wchar_t** argv) {
    try {
        require(argc==2,"Expected exact local source path");
        Runtime runtime;
        ComPtr<IMFSourceReader> reader;
        check(MFCreateSourceReaderFromURL(argv[1],nullptr,&reader),"MFCreateSourceReaderFromURL");
        check(reader->SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS,FALSE),"Disable streams");
        check(reader->SetStreamSelection(MF_SOURCE_READER_FIRST_AUDIO_STREAM,TRUE),"Select audio");
        ComPtr<IMFMediaType> type;
        check(MFCreateMediaType(&type),"MFCreateMediaType");
        WAVEFORMATEX wave{};
        wave.wFormatTag=WAVE_FORMAT_PCM;wave.nChannels=1;wave.nSamplesPerSec=44100;
        wave.nAvgBytesPerSec=88200;wave.nBlockAlign=2;wave.wBitsPerSample=16;wave.cbSize=0;
        static_assert(sizeof(WAVEFORMATEX)==18,"Unexpected WAVEFORMATEX packing");
        check(MFInitMediaTypeFromWaveFormatEx(type.Get(),&wave,sizeof(wave)),"MFInitMediaTypeFromWaveFormatEx");
        check(reader->SetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM,nullptr,type.Get()),"SetCurrentMediaType");
        verify_type(reader.Get());
        uint64_t total=0,packets=0,over=0,first_over_frame=0,max_buffers=0,events=0;
        DWORD max_packet=0,min_packet=std::numeric_limits<DWORD>::max();
        bool eos=false;
        unsigned metadata_only=0;
        for(unsigned i=0;i<1000000&&!eos;i++) {
            DWORD index=0,flags=0;LONGLONG timestamp=0;
            ComPtr<IMFSample> sample;
            check(reader->ReadSample(MF_SOURCE_READER_FIRST_AUDIO_STREAM,0,&index,&flags,&timestamp,&sample),"ReadSample");
            // C35 accepts EOS or CURRENTMEDIATYPECHANGED only.
            require((flags&~(2u|0x20u))==0,"Bad stream flags");
            if(flags&0x20u)verify_type(reader.Get());
            eos=(flags&2u)!=0;
            ++events;
            if(!sample) {
                if(!eos)require(++metadata_only<64,"Metadata-only event bound");
                continue;
            }
            metadata_only=0;
            DWORD bytes=0,buffers=0;
            check(sample->GetTotalLength(&bytes),"GetTotalLength");
            check(sample->GetBufferCount(&buffers),"GetBufferCount");
            require(bytes>0&&bytes%2==0&&buffers>0&&buffers<=4096,"Malformed packet geometry");
            uint64_t cumulative=0;
            for(DWORD n=0;n<buffers;n++){
                ComPtr<IMFMediaBuffer> buffer;
                check(sample->GetBufferByIndex(n,&buffer),"GetBufferByIndex");
                DWORD size=0;
                check(buffer->GetCurrentLength(&size),"GetCurrentLength");
                cumulative+=size;
            }
            require(cumulative==bytes,"Buffer sizes disagree with sample total");
            require(total+bytes<88200ull*60*60*24,"Duration bound");
            if(bytes>262144){if(over==0)first_over_frame=total/2; ++over;}
            total+=bytes; ++packets;
            max_packet=std::max(max_packet,bytes);min_packet=std::min(min_packet,bytes);
            max_buffers=std::max(max_buffers,static_cast<uint64_t>(buffers));
            // No Lock, ConvertToContiguousBuffer, copy, output, playback or game input.
        }
        require(eos&&packets>0&&total/2>44100ull*100,"Incomplete full observation");
        std::printf("{\"rate\":44100,\"channels\":1,\"bits\":16,\"frames\":%llu,\"packets\":%llu,\"events\":%llu,\"min_packet_bytes\":%lu,\"max_packet_bytes\":%lu,\"oversized_packets\":%llu,\"first_oversized_frame\":%llu,\"max_buffers\":%llu,\"eos\":true}\n",
            static_cast<unsigned long long>(total/2),static_cast<unsigned long long>(packets),
            static_cast<unsigned long long>(events),static_cast<unsigned long>(min_packet),
            static_cast<unsigned long>(max_packet),static_cast<unsigned long long>(over),
            static_cast<unsigned long long>(first_over_frame),static_cast<unsigned long long>(max_buffers));
        return 0;
    } catch(const std::exception& ex) {
        std::fprintf(stderr,"MF_MONO_OBSERVER_FAIL %s\n",ex.what());return 1;
    }
}
