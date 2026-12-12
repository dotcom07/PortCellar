#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <windows.h>
#include <mmsystem.h>
#include <d3d11.h>
#include <stdio.h>
#include <string.h>

#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "%s failed at %d\n", #expr, __LINE__); return 1; } } while (0)
#define HR(call) do { HRESULT hr = (call); if (FAILED(hr)) { fprintf(stderr, "%s: %08lx\n", #call, hr); return 1; } } while (0)

static int graphics(void)
{
    HWND window = CreateWindowA("STATIC", "Cellar D3D11 probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                CW_USEDEFAULT, CW_USEDEFAULT, 320, 200, NULL, NULL, NULL, NULL);
    CHECK(window);
    DXGI_SWAP_CHAIN_DESC desc = {0};
    desc.BufferDesc.Width = 256;
    desc.BufferDesc.Height = 128;
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.OutputWindow = window;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    ID3D11Device *device;
    ID3D11DeviceContext *ctx;
    IDXGISwapChain *swap;
    D3D_FEATURE_LEVEL level;
    HR(D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
       D3D11_SDK_VERSION, &desc, &swap, &device, &level, &ctx));
    CHECK(level >= D3D_FEATURE_LEVEL_11_0);
    IDXGIDevice *dxgi;
    IDXGIAdapter *adapter;
    DXGI_ADAPTER_DESC info;
    HR(ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&dxgi));
    HR(IDXGIDevice_GetAdapter(dxgi, &adapter));
    HR(IDXGIAdapter_GetDesc(adapter, &info));
    printf("adapter=%ls vendor=%04x level=%04x\n", info.Description, info.VendorId, level);
    ID3D11Texture2D *buffer, *staging;
    ID3D11RenderTargetView *view;
    HR(IDXGISwapChain_GetBuffer(swap, 0, &IID_ID3D11Texture2D, (void **)&buffer));
    HR(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)buffer, NULL, &view));
    D3D11_TEXTURE2D_DESC copy;
    ID3D11Texture2D_GetDesc(buffer, &copy);
    copy.Usage = D3D11_USAGE_STAGING;
    copy.BindFlags = copy.MiscFlags = 0;
    copy.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    HR(ID3D11Device_CreateTexture2D(device, &copy, NULL, &staging));
    for (int i = 0; i < 2; ++i) {
        float color[4] = {i, 1-i, 0, 1};
        ID3D11DeviceContext_ClearRenderTargetView(ctx, view, color);
        ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)staging, (ID3D11Resource *)buffer);
        D3D11_MAPPED_SUBRESOURCE mapped;
        HR(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)staging, 0, D3D11_MAP_READ, 0, &mapped));
        unsigned pixel = *(unsigned *)mapped.pData;
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)staging, 0);
        printf("frame=%d pixel=%08x\n", i, pixel);
        CHECK(pixel == (i ? 0xff0000ff : 0xff00ff00));
        CHECK(IDXGISwapChain_Present(swap, 1, 0) == S_OK);
    }
    ID3D11DeviceContext_Flush(ctx);
    DestroyWindow(window);
    return 0;
}

static int sound(void)
{
    WAVEFORMATEX fmt = {WAVE_FORMAT_PCM, 2, 44100, 176400, 4, 16, 0};
    HWAVEOUT out;
    char silence[17640] = {0};
    WAVEHDR header = {silence, sizeof(silence)};
    CHECK(!waveOutOpen(&out, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL));
    CHECK(!waveOutPrepareHeader(out, &header, sizeof(header)));
    CHECK(!waveOutWrite(out, &header, sizeof(header)));
    for (int i = 0; i < 300 && !(header.dwFlags & WHDR_DONE); i++) Sleep(10);
    CHECK(header.dwFlags & WHDR_DONE);
    CHECK(!waveOutUnprepareHeader(out, &header, sizeof(header)));
    CHECK(!waveOutClose(out));
    puts("PCM completed");
    return 0;
}

static int network(void)
{
    WSADATA data;
    CHECK(!WSAStartup(MAKEWORD(2,2), &data));
    SOCKET server = socket(AF_INET, SOCK_STREAM, 0), client = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int len = sizeof(addr);
    CHECK(!bind(server, (struct sockaddr *)&addr, len));
    CHECK(!getsockname(server, (struct sockaddr *)&addr, &len));
    CHECK(!listen(server, 1));
    CHECK(!connect(client, (struct sockaddr *)&addr, len));
    SOCKET peer = accept(server, NULL, NULL);
    CHECK(peer != INVALID_SOCKET);
    CHECK(send(client, "tcp", 3, 0) == 3);
    char buf[3];
    CHECK(recv(peer, buf, 3, MSG_WAITALL) == 3 && !memcmp(buf, "tcp", 3));
    closesocket(peer);
    closesocket(client);
    closesocket(server);
    WSACleanup();
    puts("TCP loopback ok");
    return 0;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "graphics")) return graphics();
    if (argc > 1 && !strcmp(argv[1], "sound")) return sound();
    if (argc > 1 && !strcmp(argv[1], "network")) return network();
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(event);
    LARGE_INTEGER start, end, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&start);
    for (int i = 0; i < 100000; ++i) {
        CHECK(SetEvent(event));
        CHECK(WaitForSingleObject(event, 1000) == WAIT_OBJECT_0);
    }
    QueryPerformanceCounter(&end);
    printf("bits=%d event_pairs=100000 elapsed_ms=%.3f\n", (int)(8 * sizeof(void*)),
           1000.0 * (end.QuadPart - start.QuadPart) / freq.QuadPart);
    CloseHandle(event);
    return 0;
}
