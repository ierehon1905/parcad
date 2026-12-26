//! Photos of the part: whether there are any, one taken here, the scene of one
//! the page traces itself, and the one that follows the window's camera.

use super::*;

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        // A path-traced photo, where the host has the renderer; GET says whether it has.
        .route("/api/photo", get(offered).post(take))
        .route("/api/photo/trace-on", put(trace_on))
        .route("/api/photo/scene", post(scene))
}

async fn offered() -> Json<serde_json::Value> {
    Json(crate::photo::offered())
}

/// The same part for the page to trace itself.
async fn scene(Json(request): Json<routes::PhotoRequest>) -> Result<Json<serde_json::Value>, Failed> {
    Ok(Json(blocking(move || routes::photo_scene(request)).await?))
}

async fn take(Json(request): Json<crate::photo::Request>) -> Result<Response, Failed> {
    let (doc, asked) = request.read().map_err(Failed)?;
    let png = blocking(move || {
        let evaluated = service::evaluate_first(&doc, None)?;
        let taken = crate::photo::take(&evaluated, &asked, std::time::Duration::from_secs(60))?;
        crate::limits::exported("photo.png", taken.png.len())?;
        Ok::<_, String>(taken.png)
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, "image/png")], png).into_response())
}

#[derive(Deserialize)]
struct TraceOn {
    trace_on: parcad_photo::Processor,
}

async fn trace_on(Json(chosen): Json<TraceOn>) -> Result<Json<serde_json::Value>, Failed> {
    blocking(move || crate::photo::choose_processor(chosen.trace_on)).await?;
    Ok(Json(crate::photo::offered()))
}

/// The photo that follows the window's camera, where this build has one.
#[cfg(feature = "gpu-photo")]
pub mod live {
    use super::*;
    use crate::live_photo;

    pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
        Router::new().route("/api/photo/live", post(stage).put(look).delete(let_go))
    }

    async fn stage(Json(request): Json<live_photo::Staging>) -> Result<Json<live_photo::Staged>, Failed> {
        Ok(Json(blocking(move || live_photo::stage(request)).await?))
    }

    async fn look(Json(at): Json<live_photo::LookAt>) -> Result<Response, Failed> {
        let picture = blocking(move || live_photo::look(at)).await?;
        Ok(([(header::CONTENT_TYPE, "application/octet-stream")], picture).into_response())
    }

    #[derive(Deserialize)]
    struct LetGo {
        window: String,
    }

    async fn let_go(Json(LetGo { window }): Json<LetGo>) -> Json<serde_json::Value> {
        live_photo::let_go(&window);
        Json(serde_json::json!({}))
    }
}

