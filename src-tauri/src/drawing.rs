//! Drawings Claude makes in its desktop app. They are pieces of a web page, so they are
//! drawn here once more, out of sight, to send them to the phone as pictures.
use anyhow::Result;
use std::path::Path;

const STYLE: &str = include_str!("drawing.css");
/// The colours of shapes, from light to dark: 50, 100, 200, 600, 800.
const COLOURS: [(&str, [&str; 5]); 9] = [
    (
        "purple",
        ["#eeedfe", "#cecbf6", "#afa9ec", "#534ab7", "#3c3489"],
    ),
    (
        "teal",
        ["#e1f5ee", "#9fe1cb", "#5dcaa5", "#0f6e56", "#085041"],
    ),
    (
        "coral",
        ["#faece7", "#f5c4b3", "#f0997b", "#993c1d", "#712b13"],
    ),
    (
        "pink",
        ["#fbeaf0", "#f4c0d1", "#ed93b1", "#993556", "#72243e"],
    ),
    (
        "gray",
        ["#efefef", "#d1d1d1", "#b3b3b3", "#5e5e5e", "#444444"],
    ),
    (
        "blue",
        ["#e6f1fb", "#b5d4f4", "#85b7eb", "#185fa5", "#0c447c"],
    ),
    (
        "green",
        ["#eaf3de", "#c0dd97", "#97c459", "#3b6d11", "#27500a"],
    ),
    (
        "amber",
        ["#faeeda", "#fac775", "#ef9f27", "#854f0b", "#633806"],
    ),
    (
        "red",
        ["#fcebeb", "#f7c1c1", "#f09595", "#a32d2d", "#791f1f"],
    ),
];
/// The only places a drawing may load something from, as in the app.
const SOURCES: &str = "https://cdnjs.cloudflare.com https://cdn.jsdelivr.net https://unpkg.com \
    https://fonts.googleapis.com https://fonts.gstatic.com";
/// A page that is not on screen gets no animation frames, which charts wait for, and slow
/// timers. Messages are not held back, so they set the pace.
const SCRIPT: &str = "document.documentElement.dataset.mode=\
    matchMedia('(prefers-color-scheme:dark)').matches?'dark':'light';\
    document.documentElement.dataset.reduceMotion='';\
    {let queue=new Map(),id=0,last=0;const c=new MessageChannel(),go=()=>c.port2.postMessage(0);\
    c.port1.onmessage=()=>{const now=performance.now();if(!queue.size)return;if(now-last<16)return go();\
    last=now;const all=queue;queue=new Map();for(const f of all.values())try{f(now)}catch(e){console.error(e)}};\
    window.requestAnimationFrame=f=>{queue.set(++id,f);if(queue.size===1)go();return id};\
    window.cancelAnimationFrame=n=>queue.delete(n)}window.sendPrompt=window.openLink=()=>{};";
/// Arrow heads take the colour of their line, which WebKit does not know how to do. Give
/// each colour a head of its own. Returns the height of the page.
#[cfg(all(feature = "desktop", target_os = "macos", not(test)))]
const HEIGHT: &str = r#"(()=>{
for(const line of document.querySelectorAll('[marker-end],[marker-start],[marker-mid]'))
for(const at of ['marker-end','marker-start','marker-mid']){
const id=/^url\(["']?#([^"')]+)/.exec(line.getAttribute(at)||'')?.[1],head=id&&document.getElementById(id);
if(!head||!head.outerHTML.includes('context-'))continue;
const style=getComputedStyle(line),own=id+'-'+(style.stroke+style.fill).replace(/\W+/g,'-');
if(!document.getElementById(own)){
const copy=head.cloneNode(true);copy.id=own;
copy.innerHTML=copy.innerHTML.replaceAll('context-stroke',style.stroke).replaceAll('context-fill',style.fill);
head.after(copy)}
line.setAttribute(at,`url(#${own})`)}
return document.body.getBoundingClientRect().height})()"#;
const ARROW: &str = r#"<svg width="0" height="0" style="position:absolute"><defs><marker id="arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M2 1L8 5L2 9" fill="none" stroke="context-stroke" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></marker></defs></svg>"#;

#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub id: String,
    pub title: String,
    pub code: String,
}
impl Drawing {
    /// The whole page, with everything the app would provide.
    pub fn page(&self) -> String {
        let mut style = String::from(STYLE);
        let shapes = ["rect", "circle", "ellipse", "polygon"];
        for (name, [c50, c100, c200, c600, c800]) in COLOURS {
            let rules = |fill, stroke, title, text| {
                let own = shapes
                    .map(|s| format!("{s}.c-{name},.c-{name}>{s}"))
                    .join(",");
                format!(
                    "{own}{{fill:{fill};stroke:{stroke}}}.c-{name}>.t,.c-{name}>.th{{fill:{title}}}.c-{name}>.ts{{fill:{text}}}"
                )
            };
            style += &rules(c50, c600, c800, c600);
            style += &format!(
                "@media(prefers-color-scheme:dark){{{}}}",
                rules(c800, c200, c100, c200)
            );
        }
        let icons = if self.code.contains("ti ti-") {
            r#"<link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/@tabler/icons-webfont@3/dist/tabler-icons.min.css">"#
        } else {
            ""
        };
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" \
             content=\"default-src 'none';script-src 'unsafe-inline' 'unsafe-eval' {SOURCES};style-src 'unsafe-inline' {SOURCES};\
             font-src data: {SOURCES};img-src data: blob: {SOURCES};connect-src {SOURCES}\">\
             <style>{style}</style>{icons}<script>{SCRIPT}</script></head><body>{ARROW}{}</body></html>",
            self.code
        )
    }
}

#[cfg(not(all(feature = "desktop", target_os = "macos", not(test))))]
pub async fn draw(_: &Drawing, _: &Path) -> Result<()> {
    anyhow::bail!("no web page view")
}
#[cfg(all(feature = "desktop", target_os = "macos", not(test)))]
pub async fn draw(drawing: &Drawing, file: &Path) -> Result<()> {
    mac::draw(drawing.page(), file).await
}
#[cfg(all(feature = "desktop", target_os = "macos", not(test)))]
mod mac {
    use anyhow::{anyhow, Context, Result};
    use block2::RcBlock;
    use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{
        NSDictionary, NSError, NSNumber, NSOperationQueue, NSPoint, NSRect, NSSize, NSString,
    };
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use std::{
        cell::{Cell, RefCell},
        path::Path,
        time::Duration,
    };
    use tokio::{
        sync::{oneshot, Mutex},
        time::{sleep, timeout},
    };

    /// As wide as in the app, which the sizes in a drawing are made for, and its margins.
    const WIDTH: f64 = 728.0;
    const HIGHEST: f64 = 4000.0;
    thread_local! {
        /// Only on the main thread.
        static VIEW: RefCell<Option<Retained<WKWebView>>> = const { RefCell::new(None) };
    }
    /// One at a time, as they share the view.
    static TURN: Mutex<()> = Mutex::const_new(());

    /// Run on the main thread. The answer may come later, through the sender.
    async fn main<T: Send + 'static>(
        work: impl FnOnce(MainThreadMarker, oneshot::Sender<T>) + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        {
            let work = Cell::new(Some((work, tx)));
            let block = RcBlock::new(move || {
                if let (Some((work, tx)), Some(main)) = (work.take(), MainThreadMarker::new()) {
                    work(main, tx)
                }
            });
            unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
        }
        rx.await.context("no answer")
    }
    fn view() -> Retained<WKWebView> {
        VIEW.with_borrow(|v| v.clone().unwrap())
    }
    fn size(height: f64) -> NSRect {
        NSRect::new(NSPoint::new(0., 0.), NSSize::new(WIDTH, height))
    }
    pub async fn draw(page: String, file: &Path) -> Result<()> {
        let _turn = TURN.lock().await;
        let result = timeout(Duration::from_secs(20), steps(page)).await;
        main(|_, tx| {
            VIEW.take();
            let _ = tx.send(());
        })
        .await?;
        std::fs::write(file, result??)?;
        Ok(())
    }
    async fn steps(page: String) -> Result<Vec<u8>> {
        main(move |main, tx| {
            let view = unsafe {
                let config = WKWebViewConfiguration::new(main);
                config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
                let view = WKWebView::initWithFrame_configuration(
                    WKWebView::alloc(main),
                    size(600.),
                    &config,
                );
                view.loadHTMLString_baseURL(&NSString::from_str(&page), None);
                view
            };
            VIEW.set(Some(view));
            let _ = tx.send(());
        })
        .await?;
        while main(|_, tx| {
            let _ = tx.send(unsafe { view().isLoading() });
        })
        .await?
        {
            sleep(Duration::from_millis(100)).await
        }
        // Charts take a second to grow to their size.
        sleep(Duration::from_millis(1500)).await;
        // The height may change with the size of the page.
        for _ in 0..2 {
            let height = height().await?;
            main(move |_, tx| {
                view().setFrameSize(size(height).size);
                let _ = tx.send(());
            })
            .await?;
            sleep(Duration::from_millis(300)).await
        }
        main(|_, tx| {
            let tx = Cell::new(Some(tx));
            let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
                if let Some(tx) = tx.take() {
                    let _ = tx.send(unsafe { image.as_ref() }.and_then(png));
                }
            });
            unsafe { view().takeSnapshotWithConfiguration_completionHandler(None, &done) }
        })
        .await?
        .ok_or_else(|| anyhow!("no picture"))
    }
    async fn height() -> Result<f64> {
        let found: f64 = main(|_, tx| {
            let tx = Cell::new(Some(tx));
            let done = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
                let value = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSNumber>());
                if let Some(tx) = tx.take() {
                    let _ = tx.send(value.map_or(0., |v| v.doubleValue()));
                }
            });
            let code = NSString::from_str(super::HEIGHT);
            unsafe { view().evaluateJavaScript_completionHandler(&code, Some(&done)) }
        })
        .await?;
        // Nothing but the margins.
        anyhow::ensure!(found > 50., "empty");
        Ok(found.ceil().min(HIGHEST))
    }
    fn png(image: &NSImage) -> Option<Vec<u8>> {
        let data = image.TIFFRepresentation()?;
        let map = NSBitmapImageRep::imageRepWithData(&data)?;
        let data = unsafe {
            map.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        Some(data.to_vec())
    }
}
