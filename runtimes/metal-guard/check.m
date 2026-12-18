// Pass an empty entry to useResources:count:usage: on a concurrent compute encoder (see check.sh).
#import <Metal/Metal.h>
#include <stdio.h>
int main(void) {
    @autoreleasepool {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        id<MTLCommandQueue> q = [dev newCommandQueue];
        id<MTLBuffer> buf = [dev newBufferWithLength:256 options:MTLResourceStorageModeShared];
        id<MTLCommandBuffer> cb = [q commandBuffer];
        id<MTLComputeCommandEncoder> enc = [cb computeCommandEncoderWithDispatchType:MTLDispatchTypeConcurrent];
        id<MTLResource> list[3] = { buf, nil, buf };
        printf("%s: calling useResources with a nil entry\n", [[dev name] UTF8String]);
        fflush(stdout);
        [enc useResources:list count:3 usage:MTLResourceUsageRead];
        [enc endEncoding];
        [cb commit];
        [cb waitUntilCompleted];
        printf("survived\n");
    }
    return 0;
}
