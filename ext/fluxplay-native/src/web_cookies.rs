//! The cookies of the app's web views, where people sign in on a platform's own page. Scripts of a
//! page cannot read a session's cookie; the app that owns the web view can.

use flux_core::{FluxError, FluxResult};
use tokio::sync::oneshot;

/// `(domain, name, value)`.
pub type Cookie = (String, String, String);

fn unavailable() -> FluxError {
    FluxError::Internal("这个系统上不能读取网页的登录状态，请改用粘贴 Cookie".to_string())
}

/// All cookies of the web views. Await it on the engine's thread.
pub async fn all() -> FluxResult<Vec<Cookie>> {
    let (tell, told) = oneshot::channel();
    let _ = nsh_core::prelude::run_on_main_thread(move || store::read(tell)).await;
    told.await.map_err(|_| unavailable())
}

/// Signs the web views out of the sites that `owned` names by their cookies' domain.
pub async fn forget(owned: impl Fn(&str) -> bool + Send + 'static) -> FluxResult<()> {
    let (tell, told) = oneshot::channel();
    let _ = nsh_core::prelude::run_on_main_thread(move || store::delete(owned, tell)).await;
    told.await.map_err(|_| unavailable())
}

#[cfg(target_os = "macos")]
mod store {
    use std::cell::RefCell;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{NSArray, NSHTTPCookie};
    use tokio::sync::oneshot::Sender;

    use super::Cookie;

    /// The cookies of the store all web views share; `None` where WebKit is not loaded.
    fn jar() -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"WKWebsiteDataStore")?;
        // SAFETY: WebKit's documented API, called on the main thread.
        unsafe {
            let store: Option<Retained<AnyObject>> = msg_send![class, defaultDataStore];
            msg_send![&*store?, httpCookieStore]
        }
    }

    fn with_cookies(then: impl FnOnce(&AnyObject, &NSArray<NSHTTPCookie>) + 'static) {
        let Some(jar) = jar() else { return };
        let then = RefCell::new(Some((then, jar.clone())));
        let block = RcBlock::new(move |cookies: *mut NSArray<NSHTTPCookie>| {
            // SAFETY: WebKit passes an array that lives through the call.
            let cookies = unsafe { cookies.as_ref() };
            if let (Some((then, jar)), Some(cookies)) = (then.borrow_mut().take(), cookies) {
                then(&jar, cookies);
            }
        });
        // SAFETY: as in `jar`; WebKit copies the block and calls it on the main thread.
        let () = unsafe { msg_send![&*jar, getAllCookies: &*block] };
    }

    pub fn read(tell: Sender<Vec<Cookie>>) {
        with_cookies(move |_, cookies| {
            let all = cookies.iter().map(|c| (c.domain().to_string(), c.name().to_string(), c.value().to_string()));
            let _ = tell.send(all.collect());
        });
    }

    pub fn delete(owned: impl Fn(&str) -> bool + 'static, tell: Sender<()>) {
        with_cookies(move |jar, cookies| {
            for c in cookies.iter().filter(|c| owned(&c.domain().to_string())) {
                // SAFETY: as in `with_cookies`; the completion handler may be null.
                let () = unsafe {
                    msg_send![jar, deleteCookie: &*c, completionHandler: std::ptr::null::<block2::Block<dyn Fn()>>()]
                };
            }
            let _ = tell.send(());
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod store {
    use tokio::sync::oneshot::Sender;

    use super::Cookie;

    // Dropping `tell` says that there is no answer.
    pub fn read(_tell: Sender<Vec<Cookie>>) {}

    pub fn delete(_owned: impl Fn(&str) -> bool + 'static, _tell: Sender<()>) {}
}
