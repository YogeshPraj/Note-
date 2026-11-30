#ifndef WXD_WEBVIEW_PDF_H
#define WXD_WEBVIEW_PDF_H

// Keep the completion subscription alive until printing finishes or its view dies.
class WxdPdfRequest : public wxEvtHandler
{
public:
    WxdPdfRequest(wxWebView* view, wxd_WebViewPdf_Callback callback, void* userdata)
        : m_view(view), m_callback(callback), m_userdata(userdata)
    {
        m_view->Bind(wxEVT_WEBVIEW_PDF_SAVED, &WxdPdfRequest::OnSaved, this);
        m_view->Bind(wxEVT_DESTROY, &WxdPdfRequest::OnDestroy, this);
    }

    void Finish(int status)
    {
        m_view->Unbind(wxEVT_WEBVIEW_PDF_SAVED, &WxdPdfRequest::OnSaved, this);
        m_view->Unbind(wxEVT_DESTROY, &WxdPdfRequest::OnDestroy, this);
        m_callback(status, m_userdata);
        delete this;
    }

private:
    void OnSaved(wxWebViewEvent& event)
    {
        Finish(event.GetInt() == 1 ? 1 : 0);
    }

    void OnDestroy(wxWindowDestroyEvent& event)
    {
        event.Skip();
        if (event.GetEventObject() == m_view)
            Finish(-1);
    }

    wxWebView* m_view;
    wxd_WebViewPdf_Callback m_callback;
    void* m_userdata;
};

#endif
