// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A camada de vídeo do macOS, por baixo dos módulos `mac/*.rs`: escrever MP4/M4A (AVAssetWriter), ler imagens e som
// de um ficheiro (AVAssetReader), capturar o ecrã e o áudio do sistema (ScreenCaptureKit) e o microfone
// (AVCaptureSession). Só entrega e recebe bytes: as contas (mistura, pausas, linha de tempo) são as do Rust, iguais
// às do Windows. Cada função que pode falhar devolve o erro em `*err` (texto a libertar com `tm_free`).

#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>

static void set_err(char **err, NSString *message) {
    if (err) *err = strdup(message.UTF8String ?: "erro desconhecido");
}

static NSString *describe(NSError *error) {
    return error ? error.localizedDescription : @"sem mais detalhes";
}

void tm_free(void *pointer) { free(pointer); }

/// Hora do relógio do sistema, em segundos: a mesma base das horas das imagens e do som capturados.
double tm_host_seconds(void) { return CMTimeGetSeconds(CMClockGetTime(CMClockGetHostTimeClock())); }

/// A zona útil (sem a Dock, esteja ela em baixo ou de lado, nem a barra de menus) do ecrã cujo canto está no ponto
/// `(x, y)` do ambiente de trabalho: canto e tamanho em pontos, medidos a partir do canto de cima desse ecrã.
/// 0 se não se encontrou o ecrã.
int tm_work_area(double x, double y, double *left, double *top, double *width, double *height) {
    @autoreleasepool {
        NSArray<NSScreen *> *screens = NSScreen.screens;
        if (screens.count == 0) return 0;
        // (o AppKit mede de baixo para cima a partir do ecrã principal; o resto da app mede de cima para baixo)
        CGFloat primary = screens.firstObject.frame.size.height;
        for (NSScreen *screen in screens) {
            NSRect frame = screen.frame, useful = screen.visibleFrame;
            CGFloat screen_top = primary - (frame.origin.y + frame.size.height);
            if (fabs(frame.origin.x - x) > 1 || fabs(screen_top - y) > 1) continue;
            *left = useful.origin.x - frame.origin.x;
            *top = (frame.origin.y + frame.size.height) - (useful.origin.y + useful.size.height);
            *width = useful.size.width;
            *height = useful.size.height;
            return 1;
        }
        return 0;
    }
}

/// Diagnóstico: abre uma janela do próprio Toth, metade branca e metade preta, por cima de tudo (como a barra de uma
/// gravação), no retângulo dado (pontos, a contar do canto de cima do ecrã principal). Serve para confirmar que as
/// janelas do Toth não entram no vídeo.
void tm_test_window(double x, double y, double width, double height) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        CGFloat primary = NSScreen.screens.firstObject.frame.size.height;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(x, primary - y - height, width, height) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.level = 25;
        window.backgroundColor = NSColor.whiteColor;
        NSView *dark = [[NSView alloc] initWithFrame:NSMakeRect(width / 2, 0, width / 2, height)];
        dark.wantsLayer = YES;
        dark.layer.backgroundColor = NSColor.blackColor.CGColor;
        [window.contentView addSubview:dark];
        [window orderFrontRegardless];
        [window display];
        // (deixa o sistema pôr a janela no ecrã)
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.6]];
        // (a janela fica viva até a app sair)
        CFBridgingRetain(window);
    }
}

/// A permissão do microfone: 0 = ainda não foi pedida, 1 = dada, 2 = recusada (ou bloqueada pelo sistema).
int tm_microphone_status(void) {
    switch ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]) {
        case AVAuthorizationStatusAuthorized: return 1;
        case AVAuthorizationStatusNotDetermined: return 0;
        default: return 2;
    }
}

/// O microfone a usar: o que tem esse identificador; sem identificador (ou se já não existe), o que o sistema tem
/// escolhido como entrada.
static AVCaptureDevice *microphone_device(const char *device_id) {
    AVCaptureDevice *chosen = device_id && device_id[0] ? [AVCaptureDevice deviceWithUniqueID:@(device_id)] : nil;
    return chosen ?: [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
}

/// O nome do microfone que se vai gravar (a libertar com `tm_free`); `NULL` se não há nenhum.
char *tm_microphone_name(const char *device_id) {
    @autoreleasepool {
        NSString *name = microphone_device(device_id).localizedName;
        return name ? strdup(name.UTF8String) : NULL;
    }
}

/// Os microfones que há: uma linha por cada um, com o identificador, um TAB e o nome (a libertar com `tm_free`).
char *tm_microphones(void) {
    @autoreleasepool {
        NSMutableArray<AVCaptureDeviceType> *types = [NSMutableArray arrayWithObject:AVCaptureDeviceTypeBuiltInMicrophone];
        // (estes dois tipos só existem a partir do macOS 14: vê-se se o sistema os tem, sem depender de mais nada
        // na ligação do programa)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
        if (&AVCaptureDeviceTypeMicrophone != NULL && &AVCaptureDeviceTypeExternal != NULL) {
            [types addObject:AVCaptureDeviceTypeMicrophone];
            [types addObject:AVCaptureDeviceTypeExternal];
#pragma clang diagnostic pop
        } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            [types addObject:AVCaptureDeviceTypeExternalUnknown];
#pragma clang diagnostic pop
        }
        AVCaptureDeviceDiscoverySession *session = [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:types mediaType:AVMediaTypeAudio position:AVCaptureDevicePositionUnspecified];
        NSMutableString *out = [NSMutableString string];
        NSMutableSet<NSString *> *seen = [NSMutableSet set];
        for (AVCaptureDevice *device in session.devices) {
            if ([seen containsObject:device.uniqueID]) continue;
            [seen addObject:device.uniqueID];
            [out appendFormat:@"%@\t%@\n", device.uniqueID, device.localizedName];
        }
        return strdup(out.UTF8String);
    }
}

/// Pede a permissão do microfone (o macOS mostra o seu aviso na primeira vez) e espera pela resposta.
int tm_microphone_request(void) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                             completionHandler:^(__unused BOOL granted) {
                                 dispatch_semaphore_signal(done);
                             }];
    dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(120 * NSEC_PER_SEC)));
    return tm_microphone_status();
}

// MARK: - Escrever

@interface TMWriter : NSObject
@property(nonatomic, strong) AVAssetWriter *writer;
@property(nonatomic, strong) AVAssetWriterInput *video;
@property(nonatomic, strong) AVAssetWriterInputPixelBufferAdaptor *adaptor;
@property(nonatomic, strong) NSMutableArray<AVAssetWriterInput *> *audio;
@property(nonatomic, strong) NSURL *url;
@property(nonatomic) CMAudioFormatDescriptionRef pcm;
@property(nonatomic) int width;
@property(nonatomic) int height;
@end

@implementation TMWriter
- (void)dealloc {
    if (_pcm) CFRelease(_pcm);
}
@end

/// Espera que a entrada aceite mais dados (o codificador pode estar ocupado). `NO` se o ficheiro falhou.
static BOOL wait_ready(TMWriter *w, AVAssetWriterInput *input) {
    for (int i = 0; i < 20000 && !input.readyForMoreMediaData; i++) {
        if (w.writer.status != AVAssetWriterStatusWriting) return NO;
        usleep(500);
    }
    return input.readyForMoreMediaData;
}

/// Cria o ficheiro: com `width` > 0 leva vídeo H.264; `audio_count` faixas AAC (estéreo, 48 kHz) com esses débitos,
/// em bits por segundo. Só áudio: fica um M4A.
void *tm_writer_open(const char *path, int width, int height, int bitrate, int fps, const int *audio_bitrates, int audio_count, char **err) {
    @autoreleasepool {
        TMWriter *w = [TMWriter new];
        w.url = [NSURL fileURLWithPath:@(path)];
        w.width = width;
        w.height = height;
        w.audio = [NSMutableArray array];
        [NSFileManager.defaultManager removeItemAtURL:w.url error:nil];
        NSError *error = nil;
        w.writer = [AVAssetWriter assetWriterWithURL:w.url fileType:(width > 0 ? AVFileTypeMPEG4 : AVFileTypeAppleM4A) error:&error];
        if (!w.writer) {
            set_err(err, [NSString stringWithFormat:@"criar o ficheiro (%@)", describe(error)]);
            return NULL;
        }
        if (width > 0) {
            NSDictionary *settings = @{
                AVVideoCodecKey : AVVideoCodecTypeH264,
                AVVideoWidthKey : @(width),
                AVVideoHeightKey : @(height),
                AVVideoColorPropertiesKey : @{
                    AVVideoColorPrimariesKey : AVVideoColorPrimaries_ITU_R_709_2,
                    AVVideoTransferFunctionKey : AVVideoTransferFunction_ITU_R_709_2,
                    AVVideoYCbCrMatrixKey : AVVideoYCbCrMatrix_ITU_R_709_2,
                },
                AVVideoCompressionPropertiesKey : @{
                    AVVideoAverageBitRateKey : @(bitrate),
                    AVVideoProfileLevelKey : AVVideoProfileLevelH264HighAutoLevel,
                    AVVideoAllowFrameReorderingKey : @NO,
                    AVVideoExpectedSourceFrameRateKey : @(fps),
                    // (uma imagem completa por segundo: saltar e arrastar no vídeo fica mais leve, a troco de um ficheiro um pouco maior)
                    AVVideoMaxKeyFrameIntervalKey : @(fps),
                },
            };
            if (![w.writer canApplyOutputSettings:settings forMediaType:AVMediaTypeVideo]) {
                set_err(err, @"o codificador H.264 não aceitou este tamanho");
                return NULL;
            }
            w.video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:settings];
            w.video.expectsMediaDataInRealTime = YES;
            w.adaptor = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:w.video
                                                                                         sourcePixelBufferAttributes:@{
                                                                                             (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange),
                                                                                             (id)kCVPixelBufferWidthKey : @(width),
                                                                                             (id)kCVPixelBufferHeightKey : @(height),
                                                                                         }];
            [w.writer addInput:w.video];
        }
        for (int i = 0; i < audio_count; i++) {
            NSDictionary *settings = @{ AVFormatIDKey : @(kAudioFormatMPEG4AAC), AVSampleRateKey : @48000, AVNumberOfChannelsKey : @2, AVEncoderBitRateKey : @(audio_bitrates[i]) };
            AVAssetWriterInput *input = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:settings];
            input.expectsMediaDataInRealTime = YES;
            // (só a primeira faixa, a mistura, toca nos leitores; as outras são para o editor)
            input.marksOutputTrackAsEnabled = (i == 0);
            if (![w.writer canAddInput:input]) {
                set_err(err, @"o codificador AAC não aceitou o áudio");
                return NULL;
            }
            [w.writer addInput:input];
            [w.audio addObject:input];
        }
        AudioStreamBasicDescription format = {0};
        format.mSampleRate = 48000;
        format.mFormatID = kAudioFormatLinearPCM;
        format.mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked;
        format.mBytesPerPacket = 4;
        format.mFramesPerPacket = 1;
        format.mBytesPerFrame = 4;
        format.mChannelsPerFrame = 2;
        format.mBitsPerChannel = 16;
        CMAudioFormatDescriptionRef pcm = NULL;
        CMAudioFormatDescriptionCreate(kCFAllocatorDefault, &format, 0, NULL, 0, NULL, NULL, &pcm);
        w.pcm = pcm;
        if (![w.writer startWriting]) {
            set_err(err, [NSString stringWithFormat:@"começar a escrever (%@)", describe(w.writer.error)]);
            return NULL;
        }
        [w.writer startSessionAtSourceTime:kCMTimeZero];
        return (__bridge_retained void *)w;
    }
}

/// Uma imagem NV12 compacta (`width` × `height` de luz e depois as cores), para o instante `seconds`.
int tm_writer_video(void *handle, const uint8_t *nv12, double seconds, char **err) {
    @autoreleasepool {
        TMWriter *w = (__bridge TMWriter *)handle;
        if (!w.video) return 1;
        if (!wait_ready(w, w.video)) {
            set_err(err, [NSString stringWithFormat:@"vídeo (%@)", describe(w.writer.error)]);
            return 0;
        }
        CVPixelBufferRef buffer = NULL;
        if (CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, w.adaptor.pixelBufferPool, &buffer) != kCVReturnSuccess || !buffer) {
            set_err(err, @"vídeo (sem memória para a imagem)");
            return 0;
        }
        CVPixelBufferLockBaseAddress(buffer, 0);
        size_t width = (size_t)w.width, height = (size_t)w.height;
        uint8_t *luma = CVPixelBufferGetBaseAddressOfPlane(buffer, 0);
        size_t luma_row = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0);
        for (size_t y = 0; y < height; y++) memcpy(luma + y * luma_row, nv12 + y * width, width);
        uint8_t *chroma = CVPixelBufferGetBaseAddressOfPlane(buffer, 1);
        size_t chroma_row = CVPixelBufferGetBytesPerRowOfPlane(buffer, 1);
        for (size_t y = 0; y < height / 2; y++) memcpy(chroma + y * chroma_row, nv12 + width * height + y * width, width);
        CVPixelBufferUnlockBaseAddress(buffer, 0);
        BOOL ok = [w.adaptor appendPixelBuffer:buffer withPresentationTime:CMTimeMake((int64_t)llround(seconds * 90000.0), 90000)];
        CVPixelBufferRelease(buffer);
        if (!ok) set_err(err, [NSString stringWithFormat:@"vídeo (%@)", describe(w.writer.error)]);
        return ok ? 1 : 0;
    }
}

/// Um bloco de som (16 bits, estéreo intercalado, 48 kHz) para a faixa `track`; `first_frame`: a posição do primeiro.
int tm_writer_audio(void *handle, int track, const int16_t *samples, int frames, int64_t first_frame, char **err) {
    @autoreleasepool {
        TMWriter *w = (__bridge TMWriter *)handle;
        if (track < 0 || track >= (int)w.audio.count || frames <= 0) return 1;
        AVAssetWriterInput *input = w.audio[(NSUInteger)track];
        if (!wait_ready(w, input)) {
            set_err(err, [NSString stringWithFormat:@"áudio (%@)", describe(w.writer.error)]);
            return 0;
        }
        size_t bytes = (size_t)frames * 4;
        CMBlockBufferRef block = NULL;
        if (CMBlockBufferCreateWithMemoryBlock(kCFAllocatorDefault, NULL, bytes, kCFAllocatorDefault, NULL, 0, bytes, kCMBlockBufferAssureMemoryNowFlag, &block) != noErr) {
            set_err(err, @"áudio (sem memória)");
            return 0;
        }
        CMBlockBufferReplaceDataBytes(samples, block, 0, bytes);
        CMSampleBufferRef sample = NULL;
        OSStatus made = CMAudioSampleBufferCreateReadyWithPacketDescriptions(kCFAllocatorDefault, block, w.pcm, frames, CMTimeMake(first_frame, 48000), NULL, &sample);
        CFRelease(block);
        if (made != noErr || !sample) {
            set_err(err, @"áudio (bloco inválido)");
            return 0;
        }
        BOOL ok = [input appendSampleBuffer:sample];
        CFRelease(sample);
        if (!ok) set_err(err, [NSString stringWithFormat:@"áudio (%@)", describe(w.writer.error)]);
        return ok ? 1 : 0;
    }
}

/// Fecha o ficheiro e larga o escritor.
int tm_writer_finish(void *handle, char **err) {
    @autoreleasepool {
        TMWriter *w = (__bridge_transfer TMWriter *)handle;
        [w.video markAsFinished];
        for (AVAssetWriterInput *input in w.audio) [input markAsFinished];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [w.writer finishWritingWithCompletionHandler:^{
            dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        if (w.writer.status != AVAssetWriterStatusCompleted) {
            set_err(err, [NSString stringWithFormat:@"fechar o ficheiro (%@)", describe(w.writer.error)]);
            return 0;
        }
        return 1;
    }
}

/// Desiste: nada fica guardado.
void tm_writer_cancel(void *handle) {
    @autoreleasepool {
        TMWriter *w = (__bridge_transfer TMWriter *)handle;
        [w.writer cancelWriting];
        [NSFileManager.defaultManager removeItemAtURL:w.url error:nil];
    }
}

// MARK: - Ler

static AVURLAsset *open_asset(const char *path) {
    return [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:@(path)] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
}

/// O tamanho da imagem, a duração e quantas faixas de áudio o ficheiro tem (largura 0: não tem imagem).
int tm_probe(const char *path, int *width, int *height, double *seconds, int *audio_tracks, char **err) {
    @autoreleasepool {
        AVURLAsset *asset = open_asset(path);
        NSArray<AVAssetTrack *> *video = [asset tracksWithMediaType:AVMediaTypeVideo];
        NSArray<AVAssetTrack *> *audio = [asset tracksWithMediaType:AVMediaTypeAudio];
        if (video.count == 0 && audio.count == 0) {
            set_err(err, @"o ficheiro não tem imagem nem som que se consiga ler");
            return 0;
        }
        CGSize size = video.count ? video.firstObject.naturalSize : CGSizeZero;
        *width = (int)llround(fabs(size.width));
        *height = (int)llround(fabs(size.height));
        *seconds = CMTimeGetSeconds(asset.duration);
        if (!isfinite(*seconds)) *seconds = 0;
        *audio_tracks = (int)audio.count;
        return 1;
    }
}

@interface TMReader : NSObject
@property(nonatomic, strong) AVURLAsset *asset;
@property(nonatomic, strong) AVAssetTrack *track;
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *output;
@property(nonatomic, strong) NSDictionary *settings;
@property(nonatomic) int width;
@property(nonatomic) int height;
@end

@implementation TMReader
/// (Re)começa a ler a partir de `seconds`: um leitor do sistema só anda para a frente.
- (BOOL)startAt:(double)seconds error:(char **)err {
    [self.reader cancelReading];
    NSError *error = nil;
    AVAssetReader *reader = [AVAssetReader assetReaderWithAsset:self.asset error:&error];
    if (!reader) {
        set_err(err, describe(error));
        return NO;
    }
    AVAssetReaderTrackOutput *output = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:self.track outputSettings:self.settings];
    output.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:output]) {
        set_err(err, @"formato não suportado");
        return NO;
    }
    [reader addOutput:output];
    reader.timeRange = CMTimeRangeMake(CMTimeMakeWithSeconds(MAX(0, seconds), 90000), kCMTimePositiveInfinity);
    if (![reader startReading]) {
        set_err(err, describe(reader.error));
        return NO;
    }
    self.reader = reader;
    self.output = output;
    return YES;
}

/// A amostra seguinte (a libertar por quem chama). `NULL` no fim; `*failed` se foi um erro.
- (CMSampleBufferRef)next:(BOOL *)failed error:(char **)err {
    CMSampleBufferRef sample = [self.output copyNextSampleBuffer];
    if (!sample && self.reader.status == AVAssetReaderStatusFailed) {
        *failed = YES;
        set_err(err, describe(self.reader.error));
    }
    return sample;
}
@end

/// Abre as imagens do vídeo (em NV12).
void *tm_video_reader_open(const char *path, int *width, int *height, double *seconds, char **err) {
    @autoreleasepool {
        TMReader *r = [TMReader new];
        r.asset = open_asset(path);
        r.track = [r.asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!r.track) {
            set_err(err, @"o ficheiro não tem imagem");
            return NULL;
        }
        r.settings = @{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)};
        r.width = (int)llround(fabs(r.track.naturalSize.width));
        r.height = (int)llround(fabs(r.track.naturalSize.height));
        *width = r.width;
        *height = r.height;
        *seconds = CMTimeGetSeconds(r.asset.duration);
        if (![r startAt:0 error:err]) return NULL;
        return (__bridge_retained void *)r;
    }
}

int tm_reader_seek(void *handle, double seconds, char **err) {
    @autoreleasepool {
        return [(__bridge TMReader *)handle startAt:seconds error:err] ? 1 : 0;
    }
}

/// A imagem seguinte, em NV12 compacto (`out` com largura × altura × 3/2 bytes). 1: há imagem; 0: fim; -1: erro.
int tm_video_reader_next(void *handle, uint8_t *out, double *time, char **err) {
    @autoreleasepool {
        TMReader *r = (__bridge TMReader *)handle;
        for (;;) {
            BOOL failed = NO;
            CMSampleBufferRef sample = [r next:&failed error:err];
            if (!sample) return failed ? -1 : 0;
            CVImageBufferRef image = CMSampleBufferGetImageBuffer(sample);
            if (!image) {
                // (amostras sem imagem, como as marcas de fim de edição: passa à seguinte)
                CFRelease(sample);
                continue;
            }
            *time = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));
            size_t width = (size_t)r.width, height = (size_t)r.height;
            CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
            const uint8_t *luma = CVPixelBufferGetBaseAddressOfPlane(image, 0);
            size_t luma_row = CVPixelBufferGetBytesPerRowOfPlane(image, 0);
            size_t luma_rows = MIN(height, CVPixelBufferGetHeightOfPlane(image, 0));
            size_t luma_width = MIN(width, CVPixelBufferGetWidthOfPlane(image, 0));
            memset(out, 16, width * height);
            memset(out + width * height, 128, width * (height / 2));
            for (size_t y = 0; y < luma_rows; y++) memcpy(out + y * width, luma + y * luma_row, luma_width);
            const uint8_t *chroma = CVPixelBufferGetBaseAddressOfPlane(image, 1);
            size_t chroma_row = CVPixelBufferGetBytesPerRowOfPlane(image, 1);
            size_t chroma_rows = MIN(height / 2, CVPixelBufferGetHeightOfPlane(image, 1));
            size_t chroma_width = MIN(width, CVPixelBufferGetWidthOfPlane(image, 1) * 2);
            for (size_t y = 0; y < chroma_rows; y++) memcpy(out + width * height + y * width, chroma + y * chroma_row, chroma_width);
            CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
            CFRelease(sample);
            return 1;
        }
    }
}

/// Abre uma faixa de áudio (0: a primeira do ficheiro), entregue em 16 bits, estéreo intercalado, 48 kHz.
void *tm_audio_reader_open(const char *path, int track, double *seconds, char **err) {
    @autoreleasepool {
        TMReader *r = [TMReader new];
        r.asset = open_asset(path);
        NSArray<AVAssetTrack *> *tracks = [r.asset tracksWithMediaType:AVMediaTypeAudio];
        if (track < 0 || track >= (int)tracks.count) {
            set_err(err, @"não tem essa faixa de áudio");
            return NULL;
        }
        r.track = tracks[(NSUInteger)track];
        r.settings = @{
            AVFormatIDKey : @(kAudioFormatLinearPCM),
            AVSampleRateKey : @48000,
            AVNumberOfChannelsKey : @2,
            AVLinearPCMBitDepthKey : @16,
            AVLinearPCMIsFloatKey : @NO,
            AVLinearPCMIsBigEndianKey : @NO,
            AVLinearPCMIsNonInterleaved : @NO,
        };
        *seconds = CMTimeGetSeconds(r.asset.duration);
        if (![r startAt:0 error:err]) return NULL;
        return (__bridge_retained void *)r;
    }
}

/// O bloco de som seguinte (`*data` a libertar com `tm_free`). 1: há som; 0: fim; -1: erro.
int tm_audio_reader_next(void *handle, int16_t **data, int *frames, double *time, char **err) {
    @autoreleasepool {
        TMReader *r = (__bridge TMReader *)handle;
        for (;;) {
            BOOL failed = NO;
            CMSampleBufferRef sample = [r next:&failed error:err];
            if (!sample) return failed ? -1 : 0;
            CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
            size_t length = block ? CMBlockBufferGetDataLength(block) : 0;
            if (length < 4) {
                CFRelease(sample);
                continue;
            }
            int16_t *copy = malloc(length);
            CMBlockBufferCopyDataBytes(block, 0, length, copy);
            *data = copy;
            *frames = (int)(length / 4);
            *time = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample));
            CFRelease(sample);
            return 1;
        }
    }
}

void tm_reader_close(void *handle) {
    @autoreleasepool {
        TMReader *r = (__bridge_transfer TMReader *)handle;
        [r.reader cancelReading];
    }
}

// MARK: - Som capturado

typedef void (*tm_audio_callback)(void *context, const float *interleaved, int frames, double at);

/// Entrega um bloco de som capturado como estéreo intercalado em vírgula flutuante (o que o motor de gravação quer),
/// seja qual for a arrumação em que o sistema o dá.
static void deliver_audio(CMSampleBufferRef sample, double at, tm_audio_callback callback, void *context) {
    CMFormatDescriptionRef description = CMSampleBufferGetFormatDescription(sample);
    const AudioStreamBasicDescription *format = description ? CMAudioFormatDescriptionGetStreamBasicDescription(description) : NULL;
    if (!format || format->mFormatID != kAudioFormatLinearPCM) return;
    int frames = (int)CMSampleBufferGetNumSamples(sample);
    if (frames <= 0) return;
    size_t needed = 0;
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, &needed, NULL, 0, NULL, NULL, 0, NULL);
    if (needed == 0) return;
    AudioBufferList *list = malloc(needed);
    CMBlockBufferRef block = NULL;
    if (CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, NULL, list, needed, NULL, NULL, kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &block) != noErr) {
        free(list);
        return;
    }
    BOOL is_float = (format->mFormatFlags & kAudioFormatFlagIsFloat) != 0;
    BOOL planar = (format->mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
    int channels = (int)format->mChannelsPerFrame;
    int bits = (int)format->mBitsPerChannel;
    float *out = calloc((size_t)frames * 2, sizeof(float));
    for (int side = 0; side < 2; side++) {
        // (mono: o mesmo som nos dois lados)
        int channel = MIN(side, channels - 1);
        const AudioBuffer *buffer = planar ? &list->mBuffers[MIN((UInt32)channel, list->mNumberBuffers - 1)] : &list->mBuffers[0];
        int step = planar ? 1 : channels;
        int offset = planar ? 0 : channel;
        int available = (int)(buffer->mDataByteSize / (UInt32)(bits / 8) / (UInt32)step);
        int count = MIN(frames, available);
        if (is_float && bits == 32) {
            const float *in = buffer->mData;
            for (int i = 0; i < count; i++) out[i * 2 + side] = in[i * step + offset];
        } else if (!is_float && bits == 16) {
            const int16_t *in = buffer->mData;
            for (int i = 0; i < count; i++) out[i * 2 + side] = in[i * step + offset] / 32768.0f;
        } else if (!is_float && bits == 32) {
            const int32_t *in = buffer->mData;
            for (int i = 0; i < count; i++) out[i * 2 + side] = in[i * step + offset] / 2147483648.0f;
        }
    }
    callback(context, out, frames, at);
    free(out);
    free(list);
    if (block) CFRelease(block);
}

static BOOL wait_for(dispatch_semaphore_t done, double seconds) {
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC))) == 0;
}

/// O que há no ecrã para capturar (pede-se ao sistema; falha sem a permissão «Gravação de ecrã»).
static SCShareableContent *shareable_content(char **err) {
    __block SCShareableContent *found = nil;
    __block NSError *failure = nil;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [SCShareableContent getShareableContentExcludingDesktopWindows:NO
                                               onScreenWindowsOnly:YES
                                                 completionHandler:^(SCShareableContent *content, NSError *error) {
                                                     found = content;
                                                     failure = error;
                                                     dispatch_semaphore_signal(done);
                                                 }];
    if (!wait_for(done, 10) || !found) {
        set_err(err, [NSString stringWithFormat:@"o macOS não deu acesso ao ecrã (%@)", describe(failure)]);
        return nil;
    }
    return found;
}

/// Um filtro para o ecrã inteiro sem as janelas do próprio Toth (a moldura e a barra da gravação): pela aplicação
/// e, se o sistema não a listar, janela a janela.
static SCContentFilter *display_filter(SCShareableContent *content, SCDisplay *display) {
    pid_t me = getpid();
    for (SCRunningApplication *app in content.applications) {
        if (app.processID == me) return [[SCContentFilter alloc] initWithDisplay:display excludingApplications:@[ app ] exceptingWindows:@[]];
    }
    NSMutableArray<SCWindow *> *own = [NSMutableArray array];
    for (SCWindow *window in content.windows) {
        if (window.owningApplication.processID == me) [own addObject:window];
    }
    return [[SCContentFilter alloc] initWithDisplay:display excludingWindows:own];
}

static BOOL start_stream(SCStream *stream, char **err) {
    __block NSError *failure = nil;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [stream startCaptureWithCompletionHandler:^(NSError *error) {
        failure = error;
        dispatch_semaphore_signal(done);
    }];
    if (!wait_for(done, 15) || failure) {
        set_err(err, [NSString stringWithFormat:@"a captura não arrancou (%@)", describe(failure)]);
        return NO;
    }
    return YES;
}

static void stop_stream(SCStream *stream) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [stream stopCaptureWithCompletionHandler:^(__unused NSError *error) {
        dispatch_semaphore_signal(done);
    }];
    wait_for(done, 5);
}

// MARK: - Ecrã

@interface TMScreen : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic, strong) NSLock *lock;
@property(nonatomic) CVPixelBufferRef latest;
@end

@implementation TMScreen
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample)) return;
    // (só as imagens completas: quando nada muda no ecrã o sistema manda avisos sem imagem)
    NSArray *attachments = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
    NSNumber *status = [attachments.firstObject objectForKey:SCStreamFrameInfoStatus];
    if (status && status.integerValue != SCFrameStatusComplete) return;
    CVPixelBufferRef image = CMSampleBufferGetImageBuffer(sample);
    if (!image) return;
    CVPixelBufferRetain(image);
    [self.lock lock];
    CVPixelBufferRef old = self.latest;
    self.latest = image;
    [self.lock unlock];
    if (old) CVPixelBufferRelease(old);
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
}

- (void)dealloc {
    if (_latest) CVPixelBufferRelease(_latest);
}
@end

/// O tamanho natural, em píxeis, do que se vai gravar: uma janela (`window` ≠ 0) ou uma área (`width` × `height`
/// píxeis). 0 se a janela já não existe.
int tm_screen_natural(uint32_t window, int width, int height, int *natural_width, int *natural_height, char **err) {
    @autoreleasepool {
        if (window == 0) {
            *natural_width = width;
            *natural_height = height;
            return 1;
        }
        SCShareableContent *content = shareable_content(err);
        if (!content) return 0;
        for (SCWindow *candidate in content.windows) {
            if (candidate.windowID != window) continue;
            CGFloat scale = 1;
            for (NSScreen *screen in NSScreen.screens) {
                // (o ecrã onde a janela está: é ele que dá os píxeis por ponto)
                CGRect bounds = CGDisplayBounds([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue]);
                if (CGRectContainsPoint(bounds, CGPointMake(CGRectGetMidX(candidate.frame), CGRectGetMidY(candidate.frame)))) scale = screen.backingScaleFactor;
            }
            *natural_width = (int)llround(candidate.frame.size.width * scale);
            *natural_height = (int)llround(candidate.frame.size.height * scale);
            return 1;
        }
        set_err(err, @"a janela já não existe");
        return 0;
    }
}

/// Começa a capturar: uma janela (`window` ≠ 0) ou a área (`x`, `y`, `width`, `height`, em píxeis do ecrã que contém
/// o ponto `(screen_x, screen_y)` do ambiente de trabalho, em pontos). As imagens saem em BGRA com `out_width` ×
/// `out_height` píxeis, sem o cursor do rato.
void *tm_screen_start(uint32_t window, double screen_x, double screen_y, int x, int y, int width, int height, int out_width, int out_height, int fps, char **err) {
    @autoreleasepool {
        SCShareableContent *content = shareable_content(err);
        if (!content) return NULL;
        SCContentFilter *filter = nil;
        SCStreamConfiguration *configuration = [SCStreamConfiguration new];
        if (window != 0) {
            for (SCWindow *candidate in content.windows) {
                if (candidate.windowID == window) filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:candidate];
            }
            if (!filter) {
                set_err(err, @"a janela já não existe");
                return NULL;
            }
            // (só existe a partir do macOS 14; pergunta-se ao objeto, para não depender de mais nada na ligação)
            if ([configuration respondsToSelector:NSSelectorFromString(@"setIgnoreShadowsSingleWindow:")]) [configuration setValue:@YES forKey:@"ignoreShadowsSingleWindow"];
        } else {
            SCDisplay *display = content.displays.firstObject;
            for (SCDisplay *candidate in content.displays) {
                if (CGRectContainsPoint(CGDisplayBounds(candidate.displayID), CGPointMake(screen_x + 1, screen_y + 1))) display = candidate;
            }
            if (!display) {
                set_err(err, @"não há ecrã para gravar");
                return NULL;
            }
            // os píxeis por ponto deste ecrã (a área vem em píxeis; o sistema quer-a em pontos)
            CGFloat scale = 1;
            CGDisplayModeRef mode = CGDisplayCopyDisplayMode(display.displayID);
            if (mode) {
                if (display.width > 0) scale = (CGFloat)CGDisplayModeGetPixelWidth(mode) / (CGFloat)display.width;
                CGDisplayModeRelease(mode);
            }
            if (scale <= 0) scale = 1;
            filter = display_filter(content, display);
            configuration.sourceRect = CGRectMake(x / scale, y / scale, width / scale, height / scale);
        }
        configuration.width = (size_t)out_width;
        configuration.height = (size_t)out_height;
        configuration.pixelFormat = kCVPixelFormatType_32BGRA;
        configuration.minimumFrameInterval = CMTimeMake(1, fps);
        configuration.queueDepth = 5;
        // (o rato não entra no vídeo: decisão do autor)
        configuration.showsCursor = NO;
        configuration.colorSpaceName = kCGColorSpaceSRGB;

        TMScreen *screen = [TMScreen new];
        screen.lock = [NSLock new];
        screen.queue = dispatch_queue_create("toth.gravacao.ecra", DISPATCH_QUEUE_SERIAL);
        screen.stream = [[SCStream alloc] initWithFilter:filter configuration:configuration delegate:screen];
        NSError *error = nil;
        if (![screen.stream addStreamOutput:screen type:SCStreamOutputTypeScreen sampleHandlerQueue:screen.queue error:&error]) {
            set_err(err, describe(error));
            return NULL;
        }
        if (!start_stream(screen.stream, err)) return NULL;
        return (__bridge_retained void *)screen;
    }
}

/// A imagem mais recente, em BGRA compacto (`out` com largura × altura × 4 bytes). 0 enquanto não chegou nenhuma.
int tm_screen_poll(void *handle, uint8_t *out, int out_width, int out_height) {
    TMScreen *screen = (__bridge TMScreen *)handle;
    [screen.lock lock];
    CVPixelBufferRef image = screen.latest;
    if (image) CVPixelBufferRetain(image);
    [screen.lock unlock];
    if (!image) return 0;
    CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
    const uint8_t *base = CVPixelBufferGetBaseAddress(image);
    size_t row = CVPixelBufferGetBytesPerRow(image);
    size_t rows = MIN((size_t)out_height, CVPixelBufferGetHeight(image));
    size_t bytes = MIN((size_t)out_width, CVPixelBufferGetWidth(image)) * 4;
    for (size_t line = 0; line < rows; line++) memcpy(out + line * (size_t)out_width * 4, base + line * row, bytes);
    CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
    CVPixelBufferRelease(image);
    return 1;
}

void tm_screen_stop(void *handle) {
    @autoreleasepool {
        TMScreen *screen = (__bridge_transfer TMScreen *)handle;
        stop_stream(screen.stream);
        // (espera pelas imagens que ainda estavam a caminho)
        dispatch_sync(screen.queue, ^{
                      });
    }
}

// MARK: - Áudio do sistema e microfone

@interface TMAudio : NSObject <SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate>
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) AVCaptureSession *session;
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic) tm_audio_callback callback;
@property(nonatomic) void *context;
@end

@implementation TMAudio
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !CMSampleBufferIsValid(sample)) return;
    deliver_audio(sample, CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample)), self.callback, self.context);
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample fromConnection:(AVCaptureConnection *)connection {
    // (a hora vem no relógio da sessão: passa-se para o do sistema, que é o das imagens)
    CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
    CMClockRef clock = self.session.synchronizationClock;
    if (clock) time = CMSyncConvertTime(time, clock, CMClockGetHostTimeClock());
    deliver_audio(sample, CMTimeGetSeconds(time), self.callback, self.context);
}
@end

/// Começa a capturar o áudio do sistema (`microphone` = 0) ou o microfone (o de `device_id`, ou o do sistema). Cada bloco é entregue a `callback`:
/// estéreo intercalado a 48 kHz e a hora da primeira amostra.
void *tm_audio_start(int microphone, const char *device_id, tm_audio_callback callback, void *context, char **err) {
    @autoreleasepool {
        TMAudio *audio = [TMAudio new];
        audio.callback = callback;
        audio.context = context;
        audio.queue = dispatch_queue_create("toth.gravacao.som", DISPATCH_QUEUE_SERIAL);
        if (!microphone) {
            SCShareableContent *content = shareable_content(err);
            if (!content) return NULL;
            SCDisplay *display = content.displays.firstObject;
            if (!display) {
                set_err(err, @"não há ecrã de onde tirar o áudio do sistema");
                return NULL;
            }
            // (o áudio do sistema vem agarrado a uma captura de ecrã: pede-se uma mínima, que não se usa)
            SCStreamConfiguration *configuration = [SCStreamConfiguration new];
            configuration.width = 2;
            configuration.height = 2;
            configuration.minimumFrameInterval = CMTimeMake(1, 1);
            configuration.showsCursor = NO;
            configuration.capturesAudio = YES;
            configuration.sampleRate = 48000;
            configuration.channelCount = 2;
            configuration.excludesCurrentProcessAudio = YES;
            audio.stream = [[SCStream alloc] initWithFilter:[[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]] configuration:configuration delegate:audio];
            NSError *error = nil;
            if (![audio.stream addStreamOutput:audio type:SCStreamOutputTypeAudio sampleHandlerQueue:audio.queue error:&error] ||
                ![audio.stream addStreamOutput:audio type:SCStreamOutputTypeScreen sampleHandlerQueue:audio.queue error:&error]) {
                set_err(err, describe(error));
                return NULL;
            }
            if (!start_stream(audio.stream, err)) return NULL;
            return (__bridge_retained void *)audio;
        }

        AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (status == AVAuthorizationStatusNotDetermined) {
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                     completionHandler:^(__unused BOOL granted) {
                                         dispatch_semaphore_signal(done);
                                     }];
            wait_for(done, 120);
            status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        }
        if (status != AVAuthorizationStatusAuthorized) {
            set_err(err, @"sem permissão para o microfone");
            return NULL;
        }
        AVCaptureDevice *device = microphone_device(device_id);
        if (!device) {
            set_err(err, @"não há microfone");
            return NULL;
        }
        NSError *error = nil;
        AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&error];
        audio.session = [AVCaptureSession new];
        if (!input || ![audio.session canAddInput:input]) {
            set_err(err, describe(error));
            return NULL;
        }
        [audio.session addInput:input];
        AVCaptureAudioDataOutput *output = [AVCaptureAudioDataOutput new];
        output.audioSettings = @{
            AVFormatIDKey : @(kAudioFormatLinearPCM),
            AVSampleRateKey : @48000,
            AVNumberOfChannelsKey : @2,
            AVLinearPCMBitDepthKey : @32,
            AVLinearPCMIsFloatKey : @YES,
            AVLinearPCMIsBigEndianKey : @NO,
            AVLinearPCMIsNonInterleaved : @NO,
        };
        [output setSampleBufferDelegate:audio queue:audio.queue];
        if (![audio.session canAddOutput:output]) {
            set_err(err, @"o microfone não aceitou o formato do som");
            return NULL;
        }
        [audio.session addOutput:output];
        [audio.session startRunning];
        if (!audio.session.isRunning) {
            set_err(err, @"o microfone não arrancou");
            return NULL;
        }
        return (__bridge_retained void *)audio;
    }
}

/// Para a captura. Depois de voltar, `callback` já não é chamado.
void tm_audio_stop(void *handle) {
    @autoreleasepool {
        TMAudio *audio = (__bridge_transfer TMAudio *)handle;
        if (audio.stream) stop_stream(audio.stream);
        [audio.session stopRunning];
        dispatch_sync(audio.queue, ^{
                      });
    }
}

// ---- Área de transferência

/// Quantas vezes a área de transferência mudou (não lê o que lá está).
int64_t tm_clipboard_serial(void) {
    @autoreleasepool {
        return (int64_t)NSPasteboard.generalPasteboard.changeCount;
    }
}

// ---- Fotografia do ecrã sem o rato, e o rato à parte

/// O ecrã cujo canto está em `(x, y)` (pontos do ambiente de trabalho), como o ScreenCaptureKit o vê. nil se não há.
static SCDisplay *display_at(double x, double y) {
    char *problem = NULL;
    SCShareableContent *content = shareable_content(&problem);
    free(problem);
    if (!content) return nil;
    SCDisplay *display = nil;
    for (SCDisplay *candidate in content.displays) {
        if (CGRectContainsPoint(CGDisplayBounds(candidate.displayID), CGPointMake(x + 1, y + 1))) display = candidate;
    }
    return display;
}

/// Quantos píxeis tem a fotografia do ecrã cujo canto está em `(x, y)`: o tamanho em pontos vezes os píxeis por
/// ponto, ambos como o ScreenCaptureKit os dá (e não como o modo do ecrã os declara, que certos monitores, por
/// exemplo com duas entradas lado a lado, dão de forma enganadora). 0 se não se sabe (antes do macOS 14).
int tm_screen_pixels(double x, double y, int *width, int *height) {
    @autoreleasepool {
        if (!NSClassFromString(@"SCScreenshotManager")) return 0;
        SCDisplay *display = display_at(x, y);
        if (!display) return 0;
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
        double scale = 1;
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
        CGRect area = filter.contentRect;
        scale = filter.pointPixelScale;
#pragma clang diagnostic pop
        if (!(scale >= 0.5 && scale <= 8) || area.size.width < 1 || area.size.height < 1) return 0;
        *width = (int)lround(area.size.width * scale);
        *height = (int)lround(area.size.height * scale);
        return 1;
    }
}

/// Fotografa, sem o rato, o ecrã cujo canto está em `(x, y)` (pontos do ambiente de trabalho), com `width` × `height`
/// píxeis, para `rgba`. 0 se não conseguiu (antes do macOS 14 não há como).
int tm_screen_still(double x, double y, int width, int height, uint8_t *rgba) {
    @autoreleasepool {
        // (a classe só existe a partir do macOS 14: procura-se pelo nome, para a app abrir nos anteriores)
        id shooter = NSClassFromString(@"SCScreenshotManager");
        if (!shooter) return 0;
        SCDisplay *display = display_at(x, y);
        if (!display) return 0;
        SCStreamConfiguration *configuration = [SCStreamConfiguration new];
        configuration.width = (size_t)width;
        configuration.height = (size_t)height;
        configuration.pixelFormat = kCVPixelFormatType_32BGRA;
        configuration.showsCursor = NO;
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
        __block CGImageRef image = NULL;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
        [shooter captureImageWithFilter:filter
                          configuration:configuration
                      completionHandler:^(CGImageRef shot, NSError *error) {
                          if (shot) image = CGImageRetain(shot);
                          dispatch_semaphore_signal(done);
                      }];
#pragma clang diagnostic pop
        if (!wait_for(done, 5) || !image) return 0;
        int ok = 0;
        if (CGImageGetWidth(image) == (size_t)width && CGImageGetHeight(image) == (size_t)height && CGImageGetBitsPerPixel(image) == 32) {
            CFDataRef data = CGDataProviderCopyData(CGImageGetDataProvider(image));
            size_t row = CGImageGetBytesPerRow(image);
            if (data && (size_t)CFDataGetLength(data) >= row * (size_t)(height - 1) + (size_t)width * 4) {
                const uint8_t *base = CFDataGetBytePtr(data);
                for (int line = 0; line < height; line++) {
                    const uint8_t *from = base + (size_t)line * row;
                    uint8_t *to = rgba + (size_t)line * (size_t)width * 4;
                    for (int i = 0; i < width; i++, from += 4, to += 4) {
                        to[0] = from[2];
                        to[1] = from[1];
                        to[2] = from[0];
                        to[3] = 255;
                    }
                }
                ok = 1;
            }
            if (data) CFRelease(data);
        }
        CGImageRelease(image);
        return ok;
    }
}

/// O rato agora: onde aponta (`x`, `y`, em pontos do ambiente de trabalho) e a imagem dele (RGBA, sem cor
/// pré-multiplicada) com o ponto ativo, em píxeis do ecrã onde está. 0 se não se vê ou não se conseguiu ler.
int tm_pointer(double *x, double *y, double *hot_x, double *hot_y, int *width, int *height, double *pixels_per_point, uint8_t *rgba, int capacity) {
    __block NSImage *picture = nil;
    __block NSPoint hot = NSZeroPoint;
    __block CGPoint at = CGPointZero;
    __block BOOL visible = NO;
    __block NSArray<NSScreen *> *screens = nil;
    void (^read)(void) = ^{
        visible = CGCursorIsVisible();
        screens = NSScreen.screens;
        NSCursor *cursor = NSCursor.currentSystemCursor;
        picture = cursor.image;
        hot = cursor.hotSpot;
        CGEventRef event = CGEventCreate(NULL);
        if (event) {
            at = CGEventGetLocation(event);
            CFRelease(event);
        }
    };
    @autoreleasepool {
        if (NSThread.isMainThread) {
            read();
        } else {
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            dispatch_async(dispatch_get_main_queue(), ^{
                read();
                dispatch_semaphore_signal(done);
            });
            if (!wait_for(done, 1)) return 0;
        }
        if (!visible || !picture || picture.size.width <= 0 || picture.size.height <= 0) return 0;
        CGFloat scale = 1;
        CGDirectDisplayID display = 0;
        uint32_t found = 0;
        if (CGGetDisplaysWithPoint(at, 1, &display, &found) != kCGErrorSuccess || found == 0) return 0;
        // (os píxeis por ponto do NSScreen; o modo do ecrã só serve de recurso, porque há monitores que o declaram mal)
        BOOL known = NO;
        for (NSScreen *screen in screens) {
            if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display && screen.backingScaleFactor > 0) {
                scale = screen.backingScaleFactor;
                known = YES;
            }
        }
        CGDisplayModeRef mode = known ? NULL : CGDisplayCopyDisplayMode(display);
        if (mode) {
            if (CGDisplayModeGetWidth(mode) > 0) scale = (CGFloat)CGDisplayModeGetPixelWidth(mode) / (CGFloat)CGDisplayModeGetWidth(mode);
            CGDisplayModeRelease(mode);
        }
        if (!(scale >= 0.5 && scale <= 8)) scale = 1;
        int w = (int)ceil(picture.size.width * scale), h = (int)ceil(picture.size.height * scale);
        if (w < 1 || h < 1 || w > 4096 || h > 4096 || w * h * 4 > capacity) return 0;
        memset(rgba, 0, (size_t)w * (size_t)h * 4);
        CGColorSpaceRef colors = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef context = CGBitmapContextCreate(rgba, (size_t)w, (size_t)h, 8, (size_t)w * 4, colors, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(colors);
        if (!context) return 0;
        // (encostado ao canto de cima, ao tamanho exato, para o ponto ativo cair no sítio)
        CGFloat pw = picture.size.width * scale, ph = picture.size.height * scale;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:context flipped:NO];
        NSGraphicsContext.currentContext.imageInterpolation = NSImageInterpolationHigh;
        [picture drawInRect:NSMakeRect(0, h - ph, pw, ph) fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
        [NSGraphicsContext restoreGraphicsState];
        CGContextRelease(context);
        for (size_t i = 0; i < (size_t)w * (size_t)h; i++) {
            uint8_t *p = rgba + i * 4;
            if (p[3] == 0 || p[3] == 255) continue;
            for (int c = 0; c < 3; c++) p[c] = (uint8_t)MIN(255, (p[c] * 255 + p[3] / 2) / p[3]);
        }
        *x = at.x;
        *y = at.y;
        *hot_x = hot.x * scale;
        *hot_y = hot.y * scale;
        *width = w;
        *height = h;
        *pixels_per_point = scale;
        return 1;
    }
}
