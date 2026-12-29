use napi_derive::napi;
use std::{collections::HashMap, sync::Mutex};
use unrender::{Browser, CancellationToken};
#[napi]
pub struct Native {
    browser: Browser,
    calls: Mutex<HashMap<u32, CancellationToken>>,
}
fn failure(e: impl ToString) -> napi::Error {
    napi::Error::from_reason(e.to_string())
}
#[napi]
impl Native {
    #[napi(constructor)]
    pub fn new(headless: bool, fallback: bool, executable: Option<String>) -> napi::Result<Self> {
        let mut builder = Browser::builder().browser_fallback(fallback);
        builder.headless = headless;
        builder.executable = executable.map(Into::into);
        Ok(Self {
            browser: builder.build().map_err(failure)?,
            calls: Mutex::default(),
        })
    }
    #[napi]
    pub fn prepare(&self, id: u32) -> napi::Result<()> {
        self.calls
            .lock()
            .map_err(failure)?
            .insert(id, CancellationToken::new());
        Ok(())
    }
    #[napi]
    pub fn cancel(&self, id: u32) -> napi::Result<()> {
        if let Some(token) = self.calls.lock().map_err(failure)?.get(&id) {
            token.cancel()
        }
        Ok(())
    }
    #[napi]
    pub async fn execute(&self, payload: String, id: u32) -> napi::Result<String> {
        let token = self
            .calls
            .lock()
            .map_err(failure)?
            .get(&id)
            .cloned()
            .ok_or_else(|| failure("missing request"))?;
        let result = async {
            let req = serde_json::from_str(&payload).map_err(failure)?;
            let p = self
                .browser
                .execute_with_cancel(req, token)
                .await
                .map_err(failure)?;
            serde_json::to_string(&p).map_err(failure)
        }
        .await;
        self.calls.lock().map_err(failure)?.remove(&id);
        result
    }
    #[napi]
    pub async fn state(&self, id: String, op: String) -> napi::Result<String> {
        let v = match op.as_str() {
            "snapshot" => serde_json::json!(self.browser.snapshot(&id).await.map_err(failure)?),
            "diff" => self.browser.diff(&id).await.map_err(failure)?,
            "close" => {
                self.browser.close_session(&id).await.map_err(failure)?;
                serde_json::Value::Null
            }
            _ => return Err(failure("unsupported operation")),
        };
        Ok(v.to_string())
    }
    #[napi]
    pub async fn close(&self) -> napi::Result<()> {
        self.browser.close().await.map_err(failure)
    }
}
