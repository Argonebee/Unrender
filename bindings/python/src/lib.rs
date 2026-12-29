use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
};
use unrender::{Browser, Request};
#[pyclass]
struct Native {
    browser: Browser,
    runtime: tokio::runtime::Runtime,
}
fn failure(e: impl ToString) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}
#[pymethods]
impl Native {
    #[new]
    #[pyo3(signature = (headless, fallback, executable=None))]
    fn new(
        headless: bool,
        fallback: bool,
        executable: Option<std::path::PathBuf>,
    ) -> PyResult<Self> {
        let mut builder = Browser::builder().browser_fallback(fallback);
        builder.headless = headless;
        builder.executable = executable;
        Ok(Self {
            browser: builder.build().map_err(failure)?,
            runtime: tokio::runtime::Runtime::new()?,
        })
    }
    fn execute(&self, py: Python<'_>, payload: String) -> PyResult<String> {
        let request: Request =
            serde_json::from_str(&payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        py.detach(|| {
            let page = self
                .runtime
                .block_on(self.browser.execute(request))
                .map_err(failure)?;
            serde_json::to_string(&page).map_err(failure)
        })
    }
    fn state(&self, py: Python<'_>, id: String, op: String) -> PyResult<String> {
        py.detach(|| {
            self.runtime.block_on(async {
                let v = match op.as_str() {
                    "snapshot" => {
                        serde_json::json!(self.browser.snapshot(&id).await.map_err(failure)?)
                    }
                    "diff" => self.browser.diff(&id).await.map_err(failure)?,
                    "close" => {
                        self.browser.close_session(&id).await.map_err(failure)?;
                        serde_json::Value::Null
                    }
                    _ => return Err(PyValueError::new_err("unsupported operation")),
                };
                Ok(v.to_string())
            })
        })
    }
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        py.detach(|| self.runtime.block_on(self.browser.close()).map_err(failure))
    }
}
#[pymodule]
fn _unrender(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Native>()
}
