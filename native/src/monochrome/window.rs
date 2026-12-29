//! A short-lived WebView2 process keeps verification off the player's window loop.
use std::{
    borrow::Cow,
    io::Write,
    time::{Duration, Instant},
};
use winit::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::Window,
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

const PAGE: &str = r#"<!doctype html><html lang="es"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src https://monochrome.st; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>body{background:#14151a;color:#fafafa;text-align:center;font:16px 'Segoe UI';margin:32px 0}iframe{border:0;width:100%;height:180px}p{color:#bbb}</style>
<h2>Monochrome</h2><p id="status">Completa la verificación para continuar.</p>
<iframe title="Verificación de Monochrome" src="https://monochrome.st/challenge"></iframe>
<script>
const frame=document.querySelector('iframe');
window.addEventListener('message',event=>{
 if(event.origin!=='https://monochrome.st'||event.source!==frame.contentWindow)return;
 const msg=event.data;
 if(msg?.type!=='monochrome-challenge')return;
 if(msg.state==='error')document.getElementById('status').textContent='No se pudo verificar. Cierra la ventana y reintenta.';
 if(msg.state==='done'&&typeof msg.token==='string'&&msg.token.length>0)window.ipc.postMessage(msg.token);
});
</script></html>"#;

#[allow(deprecated)]
pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut start = String::new();
    std::io::stdin().read_line(&mut start)?;
    if start.trim() != "verify" {
        return Err("Missing parent".into());
    }
    if let Some(token) = show(PAGE, true)? {
        std::io::stdout().write_all(token.as_bytes())?;
    }
    Ok(())
}

#[allow(deprecated)]
fn show(page: &'static str, visible: bool) -> Result<Option<String>, Box<dyn std::error::Error>> {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let events = EventLoop::<String>::with_user_event()
        .with_any_thread(true)
        .build()?;
    let output = std::rc::Rc::new(std::cell::RefCell::new(None));
    let result = output.clone();
    let proxy = events.create_proxy();
    let window = events.create_window(
        Window::default_attributes()
            .with_visible(visible)
            .with_title("Mochy · Monochrome")
            .with_inner_size(LogicalSize::new(460., 340.))
            .with_resizable(false),
    )?;
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing profile")?)
        .join("Mochy/MonochromeWebView");
    std::fs::create_dir_all(&dir)?;
    let mut ctx = WebContext::new(Some(dir));
    // The official challenge allows the HTTPS desktop parent https://tauri.localhost.
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_https_scheme(true)
        .with_custom_protocol("tauri".into(), move |_, _| {
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(Cow::Borrowed(page.as_bytes()))
                .unwrap()
        })
        .with_navigation_handler(|u| {
            matches!(
                u.as_str(),
                "https://tauri.localhost/" | "tauri://localhost/"
            )
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if req.uri().scheme_str() == Some("https")
                && req.uri().host() == Some("tauri.localhost")
                && valid(req.body())
            {
                let _ = proxy.send_event(req.into_body());
            }
        })
        .with_url("tauri://localhost/")
        .build(&window)?;
    let deadline = Instant::now() + Duration::from_secs(if visible { 180 } else { 15 });
    events.run(move |event, target| {
        let _keep_alive = (&view, &window);
        target.set_control_flow(ControlFlow::WaitUntil(deadline));
        if Instant::now() >= deadline {
            target.exit();
            return;
        }
        match event {
            Event::UserEvent(token) => {
                result.replace(Some(token));
                target.exit();
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => target.exit(),
            _ => {}
        }
    })?;
    Ok(output.take())
}

pub(super) fn valid(value: &str) -> bool {
    !value.is_empty() && value.len() <= 2048 && value.bytes().all(|b| b.is_ascii_graphic())
}

#[cfg(test)]
#[test]
#[ignore = "Requires an interactive Windows desktop with WebView2"]
fn local_webview_bridge() {
    let received = show(
        "<!doctype html><script>window.ipc.postMessage('local-bridge-test')</script>",
        false,
    )
    .unwrap();
    assert_eq!(received.as_deref(), Some("local-bridge-test"));
}
