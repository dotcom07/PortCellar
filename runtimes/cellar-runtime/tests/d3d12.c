#define COBJMACROS
#define WIDL_C_INLINE_WRAPPERS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <stdio.h>

typedef HRESULT (WINAPI *PFN_D3D12CreateDevice)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);

int main(void) {
    HMODULE d3d12 = LoadLibraryA("d3d12.dll");
    if (!d3d12) {
        fprintf(stderr, "LoadLibraryA(d3d12.dll) failed: %lu\n", GetLastError());
        return 1;
    }
    PFN_D3D12CreateDevice pD3D12CreateDevice =
        (PFN_D3D12CreateDevice)GetProcAddress(d3d12, "D3D12CreateDevice");
    if (!pD3D12CreateDevice) {
        fprintf(stderr, "D3D12CreateDevice not exported\n");
        return 2;
    }

    ID3D12Device *device = NULL;
    HRESULT hr = pD3D12CreateDevice(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device);
    if (FAILED(hr) || !device) {
        fprintf(stderr, "D3D12CreateDevice failed: 0x%08lx\n", (unsigned long)hr);
        return 3;
    }

    D3D12_COMMAND_QUEUE_DESC qdesc = {0};
    qdesc.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    ID3D12CommandQueue *queue = NULL;
    hr = ID3D12Device_CreateCommandQueue(device, &qdesc, &IID_ID3D12CommandQueue, (void **)&queue);
    if (FAILED(hr) || !queue) {
        fprintf(stderr, "CreateCommandQueue failed: 0x%08lx\n", (unsigned long)hr);
        ID3D12Device_Release(device);
        return 4;
    }

    LUID luid = ID3D12Device_GetAdapterLuid(device);
    printf("D3D12 vkd3d device created (luid=%08lx:%08lx)\n",
           (unsigned long)luid.HighPart, (unsigned long)luid.LowPart);
    ID3D12CommandQueue_Release(queue);
    ID3D12Device_Release(device);
    return 0;
}
