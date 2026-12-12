#define COBJMACROS
#include <windows.h>
#include <mshtml.h>
#include <stdio.h>

int main(void) {
    const char html[] = "<html><head><title>Cellar</title></head><body>Test</body></html>";
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, sizeof(html) - 1);
    memcpy(GlobalLock(data), html, sizeof(html) - 1);
    GlobalUnlock(data);
    IHTMLDocument2 *doc = NULL;
    IPersistStreamInit *init = NULL;
    IStream *stream = NULL;
    CLSID clsid;
    if (FAILED(OleInitialize(NULL)) ||
        FAILED(CLSIDFromString(L"{25336920-03F9-11cf-8FD0-00AA00686F13}", &clsid)) ||
        FAILED(CoCreateInstance(&clsid, NULL, CLSCTX_INPROC_SERVER, &IID_IHTMLDocument2, (void **)&doc)) ||
        FAILED(CreateStreamOnHGlobal(data, TRUE, &stream)) ||
        FAILED(IHTMLDocument2_QueryInterface(doc, &IID_IPersistStreamInit, (void **)&init)) ||
        FAILED(IPersistStreamInit_Load(init, stream))) return 1;
    DWORD start = GetTickCount();
    for (;;) {
        MSG msg;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        BSTR state = NULL;
        if (FAILED(IHTMLDocument2_get_readyState(doc, &state)) || !state) return 2;
        int ready = !wcscmp(state, L"complete");
        SysFreeString(state);
        if (ready) break;
        if (GetTickCount() - start > 10000) return 3;
        Sleep(10);
    }
    BSTR title = NULL;
    if (FAILED(IHTMLDocument2_get_title(doc, &title)) || !title || wcscmp(title, L"Cellar")) return 4;
    puts("MSHTML document title passed");
    SysFreeString(title);
    IPersistStreamInit_Release(init);
    IStream_Release(stream);
    IHTMLDocument2_Release(doc);
    OleUninitialize();
    return 0;
}
