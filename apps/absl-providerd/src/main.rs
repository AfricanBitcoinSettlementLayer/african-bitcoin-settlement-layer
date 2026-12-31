//! Provider executable. With `ABSL_LNURL_BIND` set it serves the provider's
//! LNURL-pay link, with LUD-21 verify, from its LND node.

fn main() {
    let Ok(bind) = std::env::var("ABSL_LNURL_BIND") else {
        eprintln!(
            "absl-providerd: set ABSL_LNURL_BIND (and ABSL_LNURL_BASE_URL, ABSL_LND_REST, ABSL_LND_MACAROON_FILE, ABSL_LND_TLS_CERT) to serve the provider's LNURL-pay link"
        );
        std::process::exit(2);
    };
    let setting =
        |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let number = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(default)
    };
    let config = absl_providerd::lnurl::LnurlConfig {
        base_url: setting("ABSL_LNURL_BASE_URL", &format!("http://{bind}")),
        name: setting("ABSL_LNURL_NAME", "pay"),
        min_sats: number("ABSL_LNURL_MIN_SATS", 1),
        max_sats: number("ABSL_LNURL_MAX_SATS", 1_000_000),
        expiry_seconds: u32::try_from(number("ABSL_LNURL_EXPIRY_SECONDS", 600)).unwrap_or(600),
    };
    let node = match absl_adapters::lnd::LndRest::from_env() {
        Ok(node) => node,
        Err(error) => {
            eprintln!("absl-providerd: {error}");
            std::process::exit(2);
        }
    };
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    runtime.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(&bind).await {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("absl-providerd: cannot listen on {bind}: {error}");
                std::process::exit(2);
            }
        };
        eprintln!(
            "absl-providerd: LNURL-pay at {}/.well-known/lnurlp/{}",
            config.base_url, config.name
        );
        let app = absl_providerd::lnurl::router(config, node);
        if let Err(error) = axum::serve(listener, app).await {
            eprintln!("absl-providerd: {error}");
            std::process::exit(1);
        }
    });
}
