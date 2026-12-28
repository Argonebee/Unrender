use unrender::{Browser, Result};
#[tokio::main]
async fn main() -> Result<()> {
    let b = Browser::builder().build()?;
    let p = b
        .open(
            &std::env::args()
                .nth(1)
                .unwrap_or_else(|| "https://example.com".into()),
        )
        .await?;
    println!("{}", p.markdown());
    b.close().await
}
