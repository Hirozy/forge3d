// AVFoundation renders audio against the same clock we sample for GPUI.
// Do not pass a library path to AVFoundation. Its asynchronous reads must
// refer to the exact file previously checked by the core.
#import <AVFoundation/AVFoundation.h>
#import <CoreImage/CoreImage.h>
#include <unistd.h>

@interface ForgeMovie : NSObject <AVAssetResourceLoaderDelegate>
@property int fd;
@property int64_t length;
@property NSString *type;
@property AVPlayer *player;
@property AVPlayerItemVideoOutput *output;
@property CIContext *context;
@property CGAffineTransform transform;
@end

@implementation ForgeMovie
- (void)dealloc {
    [_player pause];
    if (_fd >= 0) close(_fd);
}

- (BOOL)resourceLoader:(AVAssetResourceLoader *)loader
    shouldWaitForLoadingOfRequestedResource:(AVAssetResourceLoadingRequest *)request {
    if (![request.request.URL.scheme isEqual:@"forge3d-video"]) return NO;
    AVAssetResourceLoadingContentInformationRequest *info = request.contentInformationRequest;
    info.contentType = _type;
    info.contentLength = _length;
    info.byteRangeAccessSupported = YES;
    AVAssetResourceLoadingDataRequest *data = request.dataRequest;
    int64_t offset = data.currentOffset;
    int64_t remaining = _length - offset;
    if (!data.requestsAllDataToEndOfResource) remaining = MIN(remaining, data.requestedLength);
    while (remaining > 0 && !request.cancelled) {
        @autoreleasepool {
            NSMutableData *chunk = [NSMutableData dataWithLength:MIN(remaining, 128 * 1024)];
            ssize_t count = pread(_fd, chunk.mutableBytes, chunk.length, offset);
            if (count <= 0) {
                [request finishLoadingWithError:[NSError errorWithDomain:NSPOSIXErrorDomain
                    code:count < 0 ? errno : EIO userInfo:nil]];
                return YES;
            }
            chunk.length = count;
            [data respondWithData:chunk];
            offset += count;
            remaining -= count;
        }
    }
    if (!request.cancelled) [request finishLoading];
    return YES;
}
@end

void *forge_movie_open(int fd, int64_t length, int container, double *duration, bool *audio) {
    @autoreleasepool {
        ForgeMovie *movie = [ForgeMovie new];
        movie.fd = dup(fd);
        if (movie.fd < 0) return NULL;
        movie.length = length;
        movie.type = container == 1 ? @"com.apple.quicktime-movie" :
                     container == 2 ? @"org.webmproject.webm" : @"public.mpeg-4";
        NSString *extension = container == 1 ? @"mov" : container == 2 ? @"webm" : @"mp4";
        NSURL *url = [NSURL URLWithString:[@"forge3d-video://local/movie." stringByAppendingString:extension]];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{
            AVURLAssetReferenceRestrictionsKey: @(AVAssetReferenceRestrictionForbidAll),
            AVURLAssetShouldSupportAliasDataReferencesKey: @NO
        }];
        [asset.resourceLoader setDelegate:movie queue:dispatch_queue_create("forge3d.video", DISPATCH_QUEUE_SERIAL)];
        // These synchronous accessors run only on our dedicated worker, never
        // the GPUI thread. They also support macOS versions predating async load.
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        *duration = CMTimeGetSeconds(asset.duration);
        if (!video || !asset.playable || !isfinite(*duration) || *duration <= 0) return NULL;
        *audio = [asset tracksWithMediaType:AVMediaTypeAudio].count > 0;
        // Track coordinates run downwards, Core Image coordinates upwards.
        // Convert both sides of the track matrix (flip Y, transform, flip Y).
        // Rendering from the transformed extent below accounts for the origin.
        CGAffineTransform t = video.preferredTransform;
        movie.transform = CGAffineTransformMake(t.a, -t.b, -t.c, t.d, t.tx, -t.ty);
        AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
        movie.output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:@{
            (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
        }];
        [item addOutput:movie.output];
        movie.player = [AVPlayer playerWithPlayerItem:item];
        movie.player.allowsExternalPlayback = NO;
        movie.context = [CIContext contextWithOptions:@{kCIContextCacheIntermediates: @NO}];
        return (__bridge_retained void *)movie;
    }
}

// The caller owns an RGBA buffer of side * side pixels. A zero width means
// the last frame is still current (including while a seek is in progress).
bool forge_movie_tick(void *ptr, int playing, bool muted, double seek, double *position,
                      uint32_t side, uint32_t *width, uint32_t *height, uint8_t *rgba) {
    @autoreleasepool {
        ForgeMovie *movie = (__bridge ForgeMovie *)ptr;
        AVPlayer *player = movie.player;
        if (player.currentItem.status == AVPlayerItemStatusFailed || player.status == AVPlayerStatusFailed)
            return false;
        if (player.muted != muted) player.muted = muted;
        if (playing == 0) [player pause];
        if (seek >= 0) {
            [player seekToTime:CMTimeMakeWithSeconds(seek, 60000)
                toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
        }
        if (playing == 1) [player play];
        CMTime now = player.currentTime;
        *position = CMTimeGetSeconds(now);
        if (!CMTIME_IS_NUMERIC(now) || ![movie.output hasNewPixelBufferForItemTime:now]) return true;
        CVPixelBufferRef buffer = [movie.output copyPixelBufferForItemTime:now itemTimeForDisplay:NULL];
        if (!buffer) return true;
        CIImage *src = [CIImage imageWithCVPixelBuffer:buffer];
        CVPixelBufferRelease(buffer);
        src = [src imageByApplyingTransform:movie.transform];
        CGSize size = src.extent.size;
        if (!isfinite(size.width) || !isfinite(size.height) || size.width < 1 || size.height < 1)
            return false;
        CGFloat scale = MIN(1., side / MAX(size.width, size.height));
        src = [src imageByApplyingTransform:CGAffineTransformMakeScale(scale, scale)];
        *width = MIN(side, MAX(1, round(src.extent.size.width)));
        *height = MIN(side, MAX(1, round(src.extent.size.height)));
        CGRect bounds = (CGRect){src.extent.origin, {*width, *height}};
        CGColorSpaceRef rgb = CGColorSpaceCreateDeviceRGB();
        [movie.context render:src toBitmap:rgba rowBytes:*width * 4 bounds:bounds format:kCIFormatRGBA8 colorSpace:rgb];
        CGColorSpaceRelease(rgb);
        return true;
    }
}

void forge_movie_close(void *ptr) {
    @autoreleasepool {
        ForgeMovie *movie = (__bridge_transfer ForgeMovie *)ptr;
        [movie.player pause];
        [movie.player replaceCurrentItemWithPlayerItem:nil];
    }
}
