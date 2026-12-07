// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O reconhecimento de texto do macOS (Vision), local e sem rede, por baixo de `ocr.rs`. Como no Toth para Mac:
// modo preciso, com correção, em português e inglês.

#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <Vision/Vision.h>

typedef struct {
    char *text;
    double x, y, width, height;
} tm_text_line;

/// As linhas de texto de uma imagem RGBA (de cima para baixo, sem espaços entre linhas). Devolve quantas são (as
/// caixas vêm em píxeis da imagem), ou -1 com o erro em `*err`. `*lines` liberta-se com `tm_ocr_free`.
int tm_ocr(const uint8_t *rgba, int width, int height, tm_text_line **lines, char **err) {
    @autoreleasepool {
        *lines = NULL;
        if (width <= 0 || height <= 0) return 0;
        CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
        CFDataRef data = CFDataCreate(kCFAllocatorDefault, rgba, (CFIndex)width * height * 4);
        CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
        // (a transparência não interessa para ler texto: o quarto byte é ignorado)
        CGImageRef image = CGImageCreate((size_t)width, (size_t)height, 8, 32, (size_t)width * 4, space, kCGBitmapByteOrderDefault | kCGImageAlphaNoneSkipLast, provider, NULL, false, kCGRenderingIntentDefault);
        CGDataProviderRelease(provider);
        CFRelease(data);
        CGColorSpaceRelease(space);
        if (!image) {
            if (err) *err = strdup("não foi possível preparar a imagem");
            return -1;
        }
        VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc] init];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.usesLanguageCorrection = YES;
        request.recognitionLanguages = @[ @"pt-PT", @"en-US" ];
        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
        NSError *error = nil;
        BOOL ok = [handler performRequests:@[ request ] error:&error];
        CGImageRelease(image);
        if (!ok) {
            if (err) *err = strdup((error.localizedDescription ?: @"erro desconhecido").UTF8String);
            return -1;
        }
        NSArray<VNRecognizedTextObservation *> *found = request.results ?: @[];
        tm_text_line *out = calloc(MAX((size_t)found.count, 1), sizeof(tm_text_line));
        int count = 0;
        for (VNRecognizedTextObservation *observation in found) {
            NSString *text = [observation topCandidates:1].firstObject.string;
            if (text.length == 0) continue;
            // (o Vision mede de baixo para cima e de 0 a 1)
            CGRect box = observation.boundingBox;
            out[count].text = strdup(text.UTF8String);
            out[count].x = box.origin.x * width;
            out[count].y = (1.0 - box.origin.y - box.size.height) * height;
            out[count].width = box.size.width * width;
            out[count].height = box.size.height * height;
            count++;
        }
        *lines = out;
        return count;
    }
}

void tm_ocr_free(tm_text_line *lines, int count) {
    if (!lines) return;
    for (int i = 0; i < count; i++) free(lines[i].text);
    free(lines);
}
