use super::App;
use axum::{
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};

#[cfg(with_ui)]
#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist/"]
struct Assets;

#[cfg(with_ui)]
pub async fn asset(State(state): State<App>, uri: Uri) -> Response {
    // Let React Router handle deep links. Missing scripts must remain real 404s.
    let name = match uri.path().trim_matches('/') {
        "" | "login" | "network" | "tasks" | "logs" | "system" | "settings" => "index.html",
        other => other,
    };
    match Assets::get(name) {
        Some(file) if name == "index.html" => {
            // Inject the validated prefix at request time so one binary works
            // at every mount point, including a direct visit to a nested page.
            let html = String::from_utf8_lossy(&file.data).replacen(
                r#"<base href="/" />"#,
                &format!(r#"<base href="{}" />"#, state.base_path.as_str()),
                1,
            );
            ([("content-type", "text/html")], html).into_response()
        }
        Some(file) => {
            let mime = mime_guess::from_path(name).first_or_octet_stream();
            ([("content-type", mime.as_ref())], file.data).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(not(with_ui))]
pub async fn asset(_: State<App>, _: Uri) -> Response {
    (
        StatusCode::NOT_FOUND,
        "Frontend assets not built. Run the Vite dev server or build web/dist.",
    )
        .into_response()
}
