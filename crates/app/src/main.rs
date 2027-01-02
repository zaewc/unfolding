use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};
use unfolding_app::{
    auth::AuthState, config::Config, http::router_with, rate_limit::Limiter, worker,
};

const USAGE: &str = "usage: unfolding-app [api|worker]";

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1);
    let config = Config::from_env()?;
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_target(false)
                .with_filter(
                    tracing_subscriber::filter::Targets::new()
                        .with_target("unfolding_app", config.log_level),
                ),
        )
        .try_init()?;
    unfolding_app::panic_hook::install();
    match mode.as_deref() {
        None | Some("api") => serve_api(config).await,
        Some("worker") => run_worker(config).await,
        Some(_) => Err(USAGE.into()),
    }
}

async fn serve_api(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    tracing::info!(address = %listener.local_addr()?, "api_listening");
    let mut extra = axum::Router::new();
    // One bucket set per group (#509); routes in a group share a user's tokens.
    let limits = config.rate_limits;
    let github_limit = std::sync::Arc::new(Limiter::new(limits.github_per_user));
    let document_limit = std::sync::Arc::new(Limiter::new(limits.documents_per_user));
    if config.github.is_some() || config.webhook_secret.is_some() {
        let url = config.database_url.as_ref().ok_or(
            "UNFOLDING_DATABASE_URL is required when GitHub login or webhooks are configured",
        )?;
        let pool = unfolding_adapters::db::connect(url.expose(), Default::default())
            .await
            .map_err(|_| "could not connect to the database (UNFOLDING_DATABASE_URL)")?;
        if let Some(github) = &config.github {
            tracing::info!("auth_routes_enabled");
            tracing::info!("consent_routes_enabled");
            extra = extra.merge(unfolding_app::consent::routes(
                unfolding_app::consent::ConsentState {
                    pool: pool.clone(),
                    policy: Default::default(),
                    web_origin: config.web_origin.clone(),
                    gate: unfolding_app::consent::Gate {
                        external_ai_enabled: config.external_ai_transfer_enabled,
                        external_image_enabled: config.external_image_transfer_enabled,
                    },
                },
            ));
            if let (true, Some(max_bytes)) =
                (config.document_upload_enabled, config.document_max_bytes)
            {
                tracing::info!("document_routes_enabled");
                let cipher =
                    unfolding_adapters::credential_cipher::EnvelopeCipher::from_lookup(|name| {
                        std::env::var(name)
                    })?;
                let cipher: std::sync::Arc<dyn unfolding_domain::credentials::CredentialCipher> =
                    std::sync::Arc::new(cipher);
                if let Some(parse) = unfolding_app::preview::PreviewConfig::from_env()? {
                    tracing::info!("preview_route_enabled");
                    extra = extra.merge(unfolding_app::preview::routes(
                        unfolding_app::preview::PreviewState {
                            pool: pool.clone(),
                            policy: Default::default(),
                            web_origin: config.web_origin.clone(),
                            gate: Default::default(),
                            cipher: cipher.clone(),
                            config: parse,
                            parser: unfolding_adapters::pdf_ocr::OcrParser::from_env(),
                            limit: document_limit.clone(),
                            parses: std::sync::Arc::new(tokio::sync::Semaphore::new(
                                config.preview_max_concurrent,
                            )),
                        },
                    ));
                }
                extra = extra.merge(unfolding_app::document::routes(
                    unfolding_app::document::DocumentState {
                        pool: pool.clone(),
                        policy: Default::default(),
                        web_origin: config.web_origin.clone(),
                        gate: Default::default(),
                        cipher,
                        max_bytes,
                        retention_days: config.document_retention_days,
                        quota: config.document_quota,
                        limit: document_limit,
                    },
                ));
                if let Some(settings) = unfolding_app::document_parse::ParseSettings::from_env()? {
                    tracing::info!("document_parse_route_enabled");
                    extra = extra.merge(unfolding_app::document_parse::routes(
                        unfolding_app::document_parse::ParseState {
                            pool: pool.clone(),
                            policy: Default::default(),
                            web_origin: config.web_origin.clone(),
                            gate: Default::default(),
                            settings,
                        },
                    ));
                }
            }
            extra = extra.merge(unfolding_app::account::routes(
                unfolding_app::account::DeletionState {
                    pool: pool.clone(),
                    policy: Default::default(),
                    web_origin: config.web_origin.clone(),
                },
            ));
            extra = extra.merge(unfolding_app::provider_deletion::user_routes(
                unfolding_app::provider_deletion::UserState {
                    pool: pool.clone(),
                    policy: Default::default(),
                },
            ));
            if !config.operator_github_ids.is_empty() {
                tracing::info!("ai_spend_routes_enabled");
                extra = extra.merge(unfolding_app::spend::routes(
                    unfolding_app::spend::SpendState {
                        pool: pool.clone(),
                        policy: Default::default(),
                        operators: config.operator_github_ids.clone(),
                    },
                ));
                tracing::info!("ai_provider_deletion_routes_enabled");
                extra = extra.merge(unfolding_app::provider_deletion::routes(
                    unfolding_app::provider_deletion::ProviderDeletionState {
                        pool: pool.clone(),
                        policy: Default::default(),
                        web_origin: config.web_origin.clone(),
                        operators: config.operator_github_ids.clone(),
                    },
                ));
            }
            // Disconnect works without App configuration: it only restricts stored state.
            extra = extra.merge(unfolding_app::github_disconnect::routes(
                unfolding_app::github_disconnect::DisconnectState {
                    pool: pool.clone(),
                    policy: Default::default(),
                    web_origin: config.web_origin.clone(),
                },
            ));
            // Installation rows come from the webhook scope, so both must be configured.
            if let (Some(slug), Some(scope)) = (&github.app_slug, config.webhook_installation_scope)
            {
                tracing::info!("github_connect_routes_enabled");
                extra = extra.merge(unfolding_app::github_connect::routes(
                    unfolding_app::github_connect::ConnectState {
                        pool: pool.clone(),
                        policy: Default::default(),
                        web_origin: config.web_origin.clone(),
                        app_slug: slug.clone(),
                        reauthorize: unfolding_adapters::github_oauth::OAuthApp::new(
                            github.client_id.clone(),
                            github.client_secret.expose(),
                            github.reauthorize_uri.clone(),
                        ),
                        endpoints: Default::default(),
                        http: unfolding_adapters::github_oauth::http_client()?,
                        api_base: "https://api.github.com".into(),
                        scope,
                    },
                ));
            }
            // Repository listing needs App credentials for installation tokens (#284).
            if let Some(credentials) =
                unfolding_adapters::github_installation_token::GithubAppCredentials::from_env()?
            {
                use unfolding_app::github_repositories::{RepositoryState, routes};
                tracing::info!("github_repository_routes_enabled");
                extra = extra.merge(routes(RepositoryState {
                    pool: pool.clone(),
                    policy: Default::default(),
                    lister: unfolding_adapters::github_repositories::Lister {
                        pool: pool.clone(),
                        tokens:
                            unfolding_adapters::github_installation_token::GithubAppTokenProvider::new(
                                credentials,
                            ),
                        http: unfolding_adapters::github_oauth::http_client()?,
                        api_base: "https://api.github.com".into(),
                    },
                    limit: github_limit.clone(),
                }));
                // Project creation re-verifies the selection with the same credentials (#286).
                if let Some(credentials) =
                    unfolding_adapters::github_installation_token::GithubAppCredentials::from_env()?
                {
                    tracing::info!("github_project_routes_enabled");
                    let project_routes = if config.analysis_enabled {
                        tracing::info!("analysis_start_route_enabled");
                        unfolding_app::projects::routes_with_analysis
                    } else {
                        unfolding_app::projects::routes
                    };
                    extra = extra.merge(project_routes(
                        unfolding_app::projects::ProjectState {
                            pool: pool.clone(),
                            policy: Default::default(),
                            web_origin: config.web_origin.clone(),
                            lister: unfolding_adapters::github_repositories::Lister {
                                pool: pool.clone(),
                                tokens: unfolding_adapters::github_installation_token::GithubAppTokenProvider::new(credentials),
                                http: unfolding_adapters::github_oauth::http_client()?,
                                api_base: "https://api.github.com".into(),
                            },
                            limit: github_limit,
                            gate: unfolding_app::consent::Gate {
                                external_ai_enabled: config.external_ai_transfer_enabled,
                                external_image_enabled: config.external_image_transfer_enabled,
                            },
                        },
                    ));
                }
            }
            extra = extra.merge(unfolding_app::auth::routes(AuthState {
                pool: pool.clone(),
                app: unfolding_adapters::github_oauth::OAuthApp::new(
                    github.client_id.clone(),
                    github.client_secret.expose(),
                    github.redirect_uri.clone(),
                ),
                endpoints: Default::default(),
                http: unfolding_adapters::github_oauth::http_client()?,
                policy: Default::default(),
                web_origin: config.web_origin.clone(),
                limit: std::sync::Arc::new(Limiter::new(limits.auth_per_ip)),
            }));
        }
        if let Some(secret) = &config.webhook_secret {
            tracing::info!("webhook_route_enabled");
            extra = extra.merge(unfolding_app::webhook::routes(
                unfolding_app::webhook::WebhookState {
                    pool,
                    secret: secret.expose().as_bytes().to_vec(),
                    installation_scope: config.webhook_installation_scope,
                    failures: std::sync::Arc::new(Limiter::new(limits.webhook_failures_per_ip)),
                },
            ));
        }
    }
    if config.github.is_none() {
        tracing::warn!("auth_routes_disabled");
    }
    let app = router_with(extra);
    // The peer address keys the per-IP limits; forwarded headers are not trusted.
    let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

/// Migrations are applied by the deploy step, never implicitly here.
async fn run_worker(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    // Same switches as the API (#511): jobs mint AI transfer permits from this gate.
    let gate = unfolding_app::consent::Gate {
        external_ai_enabled: config.external_ai_transfer_enabled,
        external_image_enabled: config.external_image_transfer_enabled,
    };
    let url = config
        .database_url
        .ok_or("UNFOLDING_DATABASE_URL is required in worker mode")?;
    let pool = unfolding_adapters::db::connect(url.expose(), Default::default())
        .await
        .map_err(|_| "could not connect to the database (UNFOLDING_DATABASE_URL)")?;
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown().await;
        let _ = stop.send(true);
    });
    let purge = tokio::spawn(unfolding_app::purge::run(
        pool.clone(),
        config.purge_interval,
        stopped.clone(),
    ));
    let ops = tokio::spawn(unfolding_app::ops_metrics::run(
        pool.clone(),
        unfolding_app::ops_metrics::INTERVAL,
        stopped.clone(),
    ));
    // Job kinds register here as their issues land (analysis, lessons, ...).
    let mut registry = worker::Registry::default();
    if let Some(settings) = unfolding_app::document_parse::ParseSettings::from_env()? {
        tracing::info!("document_parse_job_enabled");
        let cipher = unfolding_adapters::credential_cipher::EnvelopeCipher::from_lookup(|name| {
            std::env::var(name)
        })?;
        unfolding_app::document_parse::register(
            &mut registry,
            unfolding_app::document_parse::ParseJob {
                pool: pool.clone(),
                cipher: std::sync::Arc::new(cipher),
                gate,
                settings,
                parser: unfolding_adapters::pdf_ocr::OcrParser::from_env(),
            },
        );
    }
    // Installation webhook jobs stay queued until App credentials and the webhook scope exist.
    if let (Some(scope), Some(credentials)) = (
        config.webhook_installation_scope,
        unfolding_adapters::github_installation_token::GithubAppCredentials::from_env()?,
    ) {
        use unfolding_adapters::installation_reconcile::{JOB_KIND, Reconciler};
        tracing::info!("installation_reconcile_job_enabled");
        let job = std::sync::Arc::new(Reconciler {
            pool: pool.clone(),
            tokens: unfolding_adapters::github_installation_token::GithubAppTokenProvider::new(
                credentials,
            ),
            http: unfolding_adapters::github_oauth::http_client()?,
            api_base: "https://api.github.com".into(),
            scope,
        });
        registry.register(JOB_KIND, move |claimed| {
            let job = job.clone();
            async move {
                job.run(&claimed).await.map_err(|f| worker::JobError {
                    code: f.code,
                    retryable: f.retryable,
                    wait: None,
                })
            }
        });
    }
    worker::run(pool, registry, worker::Settings::default(), stopped).await;
    // Let an in-flight purge finish instead of cutting its DELETE short.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), purge).await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), ops).await;
    Ok(())
}

async fn shutdown() {
    let interrupt = async {
        tokio::signal::ctrl_c()
            .await
            .expect("register interrupt signal")
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("register termination signal")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! { _ = interrupt => {}, _ = terminate => {} }
    tracing::info!("shutdown_signal");
}
