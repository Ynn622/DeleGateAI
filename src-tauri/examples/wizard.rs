//! Offline smoke test using the release frontend and a real platform webview.
#[path = "../src/qr.rs"]
mod qr;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU8, Ordering};
const LINK: &str = "https://t.me/demo_bot?start=0123456789abcdef0123456789abcdef";
static STAGE: AtomicU8 = AtomicU8::new(1);
#[tauri::command]
fn snapshot() -> Value {
    let n = STAGE.load(Ordering::SeqCst);
    json!({"agents":{"codex":true,"claude":n==1||n>=7},"revision":n,"notify":n>=7,"status":if n==3{"Telegram 不接受此 Token"}else{"正在驗證"},"phase":match n{2=>"checking",3=>"error",4=>"pair",5=>"confirm",6..=8=>"ready",_=>"new"},"page":match n{2|3=>3,4|5=>4,6|8=>5,7=>8,_=>1},"bot":"demo_bot","code":"/start 0123456789abcdef0123456789abcdef","link":LINK,"user":"test","owner":"555","challenge":"challenge"})
}
#[tauri::command]
fn pairing_qr() -> Option<Vec<String>> {
    qr::rows(LINK)
}
#[tauri::command]
fn connect(token: String, agents: Value) {
    assert_eq!(agents, json!({"codex":true,"claude":false}));
    assert!(token.starts_with("1234:"));
    let retry = STAGE.load(Ordering::SeqCst) == 3;
    STAGE.store(2, Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        STAGE.store(if retry { 4 } else { 3 }, Ordering::SeqCst)
    });
}
#[tauri::command]
fn approve(challenge: String, allow: bool) {
    assert!(allow && challenge == "challenge");
    STAGE.store(6, Ordering::SeqCst)
}
#[tauri::command]
fn enable_notify() {
    STAGE.store(7, Ordering::SeqCst)
}
#[tauri::command]
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
async fn observed(window: tauri::WebviewWindow, step: String, overflow: i32) {
    #[cfg(target_os = "macos")]
    if let Some(folder) = std::env::var_os("HUB_PREVIEW_DIR") {
        use block2::RcBlock;
        use objc2_app_kit::NSImage;
        use objc2_foundation::NSError;
        use objc2_web_kit::WKWebView;
        static SHOT: AtomicU8 = AtomicU8::new(0);
        let file = std::path::PathBuf::from(folder).join(format!(
            "step-{}.tiff",
            SHOT.fetch_add(1, Ordering::Relaxed)
        ));
        let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
        let tx = std::sync::Mutex::new(Some(tx));
        window
            .with_webview(move |w| unsafe {
                let view = &*(w.inner() as *const WKWebView);
                let done = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
                    let ok = if image.is_null() {
                        false
                    } else {
                        let data = (*image).TIFFRepresentation().unwrap();
                        std::fs::write(&file, data.to_vec()).is_ok()
                    };
                    tx.lock().unwrap().take().unwrap().send(ok).unwrap();
                });
                view.takeSnapshotWithConfiguration_completionHandler(None, &done);
            })
            .unwrap();
        assert!(rx.await.unwrap());
    }
    println!("WebView: {step} overflow={overflow}");
    if overflow > 2 {
        std::process::exit(2)
    }
    if step.contains("配對你的") {
        STAGE.store(5, Ordering::SeqCst)
    }
    if step.contains("通知已開啟") {
        STAGE.store(8, Ordering::SeqCst)
    }
    if step.contains("已連上") && STAGE.load(Ordering::SeqCst) == 8 {
        std::process::exit(0)
    }
}
fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(25));
        std::process::exit(3)
    });
    tauri::Builder::default().invoke_handler(tauri::generate_handler![snapshot,pairing_qr,connect,approve,enable_notify,observed])
 .setup(|app|{
 #[cfg(target_os="macos")]app.set_activation_policy(tauri::ActivationPolicy::Accessory);
 // WebKitGTK gives a hidden window no size, so nothing would fit in it.
 tauri::WebviewWindowBuilder::new(app,"setup",tauri::WebviewUrl::App("index.html".into()))
 .inner_size(720.,526.).visible(cfg!(target_os="linux")).background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled).initialization_script(r#"
 window.addEventListener('DOMContentLoaded',()=>{
 let last='';
 let seen='',retried=false;
 const fail=text=>window.__TAURI__.core.invoke('observed',{step:text,overflow:99});
 setInterval(async()=>{
 const input=document.getElementById('token'),go=document.getElementById('next');
 if(document.getElementById('form').hidden){
   if(input.value)return fail('token kept after leaving the page');
 }else if(input.value){
   if(input.disabled&&go.disabled&&go.textContent.includes('驗證中'))seen='checking';
   if(seen==='checking'&&!input.disabled&&!retried){
     if(!input.value.startsWith('1234:')||!document.getElementById('note').className.includes('error'))return fail('retry state wrong');
     retried=true;go.click();
   }
 }else if(seen)return fail('token cleared while checking');
 if(document.getElementById('title').textContent.includes('配對你的')&&!retried)return fail('retry skipped');
 const step=document.getElementById('title').textContent;
 if(step.includes('配對你的')&&!document.querySelector('#qr:not([hidden]) path'))return;
 if(!step||step===last||step.includes('正在準備'))return;
 last=step;
 await window.__TAURI__.core.invoke('observed',{step,overflow:Math.max(document.body.scrollHeight-innerHeight,document.body.scrollWidth-innerWidth)});
 if(getComputedStyle(document.body).display!=='flex')throw Error('stylesheet missing');
 if(step.includes('選擇 AI')){
   const a=document.getElementById('codex'),b=document.getElementById('claude');
   a.checked=false;b.checked=false;
   document.getElementById('next').click();
   if(!document.getElementById('note').textContent.includes('至少'))throw Error('empty selection');
   a.click();
 }
 if(step.includes('驗證 Bot'))document.getElementById('token').value='1234:abcdefghijklmnopqrstuv';
 if(step.includes('已連上'))document.getElementById('back').click();
 else if(!step.includes('配對你的'))document.getElementById('next').click();
 },160);
 });
 "#).build()?;
 Ok(())
 }).run(tauri::generate_context!()).unwrap()
}
