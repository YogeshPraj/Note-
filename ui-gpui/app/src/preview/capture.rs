//! Scripts that drive the retained `preview-export.js` page module.
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(crate) struct Request<'a> {
    pub id: u64,
    pub action: &'static str,
    pub sources: &'a [String],
}

/// Loads the exporter (and html2canvas for bitmap actions) on demand, then runs one capture.
/// Failures before the exporter exists are reported through the same `preview-export:` channel.
///
/// # Errors
/// The request cannot be serialized.
pub(crate) fn capture(request: &Request<'_>) -> serde_json::Result<String> {
    let json = serde_json::to_string(request)?;
    let bitmap = request.action != "pdf" && request.action != "docx" && request.action != "clipboard";
    Ok(format!(
        "(async()=>{{const req={json};const fail=m=>window.noteppPost('preview-export:'+JSON.stringify({{id:req.id,error:String(m)}}));\
         const load=src=>new Promise((ok,no)=>{{const s=document.createElement('script');s.src=new URL(src,location.href);s.onload=ok;s.onerror=()=>no(new Error('Cannot load '+src));document.head.appendChild(s);}});\
         try{{if(!window.noteppExport)await load('/preview-export.js');if({bitmap}&&!window.html2canvas)await load('/html2canvas.min.js');await window.noteppExport.capture(req);}}catch(e){{fail(e&&e.message||e);}}}})();"
    ))
}

/// Draws Mermaid source out of sight in the page and returns a PNG through the `agent-done:` channel.
/// The page loads Mermaid on demand; failures before the page function exists are reported on the same channel.
///
/// # Errors
/// The request cannot be serialized.
pub(crate) fn diagram(id: u64, source: &str) -> serde_json::Result<String> {
    let data = serde_json::to_string(&serde_json::json!({ "id": id, "source": source }))?;
    Ok(format!(
        "(async()=>{{const d={data};const fail=m=>window.noteppPost('agent-done:'+JSON.stringify({{id:d.id,error:String(m)}}));\
         try{{if(!window.mermaid)await new Promise((ok,no)=>{{const s=document.createElement('script');s.src=new URL('/mermaid.min.js',location.href);s.onload=ok;s.onerror=()=>no(new Error('Cannot load Mermaid'));document.head.appendChild(s);}});\
         window.np.agentDiagram(String(d.id),d.source);}}catch(e){{fail(e&&e.message||e);}}}})();"
    ))
}

/// Builds the print surface for a plain-text snapshot. The text is assigned as `textContent`, so it is never parsed as HTML.
/// The page reports readiness through the export channel and removes the surface when printing ends.
///
/// # Errors
/// The snapshot cannot be serialized.
pub(crate) fn print_text(id: u64, title: &str, text: &str, font: &str, points: u16) -> serde_json::Result<String> {
    let data = serde_json::to_string(&serde_json::json!({ "id": id, "title": title, "text": text, "font": font, "points": points }))?;
    Ok(format!(
        "(()=>{{const d={data};document.getElementById('print-export')?.remove();\
         const host=document.createElement('div');host.id='print-export';const pre=document.createElement('pre');\
         pre.style.cssText=\"margin:0;white-space:pre-wrap;word-break:break-all;tab-size:4;color:#000;background:#fff\";\
         pre.style.fontFamily=(d.font?JSON.stringify(d.font)+',':'')+\"'Cascadia Mono',Consolas,monospace\";pre.style.fontSize=d.points+'pt';\
         pre.textContent=d.text;host.appendChild(pre);document.body.appendChild(host);const title=document.title;document.title=d.title;\
         let done=false;const clean=()=>{{if(done)return;done=true;host.remove();document.title=title;window.removeEventListener('afterprint',clean);window.noteppPost('preview-export:'+JSON.stringify({{id:d.id,finished:true,cancelled:false}}));}};\
         window.addEventListener('afterprint',clean);setTimeout(clean,600000);\
         requestAnimationFrame(()=>requestAnimationFrame(()=>window.noteppPost('preview-export:'+JSON.stringify({{id:d.id,printReady:true}}))));}})();"
    ))
}
/// Removes the print surface and reports whether the user cancelled while the native print ran.
pub(crate) fn finish_pdf(id: u64) -> String {
    format!(
        "(()=>{{const c=window.noteppExport?window.noteppExport.finishPdf({id}):false;window.noteppPost('preview-export:'+JSON.stringify({{id:{id},finished:true,cancelled:!!c}}));}})();"
    )
}

pub(crate) fn cancel(id: u64) -> String {
    format!("if(window.noteppExport){{window.noteppExport.cancel();window.noteppExport.cancelPdf({id});}}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_text_is_data_not_markup() {
        let script = print_text(4, "a</title>", "</pre><script>x</script>", "Fira Code", 11).unwrap();
        assert!(script.contains(r#""text":"</pre><script>x</script>""#) && script.contains("pre.textContent=d.text"));
        assert!(!script.contains("innerHTML"));
        assert!(script.contains(r#""font":"Fira Code","points":11"#));
    }

    #[test]
    fn capture_loads_bitmap_support_only_for_bitmap_actions() {
        let sources = vec!["a\"b.png".to_owned()];
        let image = capture(&Request { id: 3, action: "image", sources: &sources }).unwrap();
        let docx = capture(&Request { id: 3, action: "docx", sources: &sources }).unwrap();
        assert!(image.contains("if(true&&") && docx.contains("if(false&&"));
        assert!(image.contains(r#""sources":["a\"b.png"]"#));
    }
}
