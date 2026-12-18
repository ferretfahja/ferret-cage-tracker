use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;
use futures_util::{SinkExt, StreamExt};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

#[derive(Clone)]
struct AppState {
    pool: SqlitePool,
    tx: broadcast::Sender<String>,
    admin_password: String,
    volunteer_pin: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Cage {
    id: i64,
    location: String,
    cage_no: String,
    status: String,
    cycle_days: i64,
    last_clean: Option<String>,
    last_bedding: Option<String>,
    last_water: Option<String>,
    last_food: Option<String>,
    last_bedding_by: Option<String>,
    last_water_by: Option<String>,
    last_food_by: Option<String>,
}

#[derive(Clone, Copy, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
enum TaskType {
    Bedding,
    Water,
    Food,
}

#[derive(Deserialize)]
struct LoginReq {
    password: String,
}

#[derive(Deserialize)]
struct PinReq {
    pin: String,
}

#[derive(Deserialize)]
struct CageReq {
    location: String,
    cage_no: String,
    status: Option<String>,
    cycle_days: Option<i64>,
}

#[derive(Deserialize)]
struct CleanReq {
    cage_ids: Vec<i64>,
    task_types: Vec<TaskType>,
    done_by: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .init();

    dotenvy::dotenv().ok();

    let db_path = std::env::var("DATABASE_PATH").unwrap_or_else(|_| "/app/data/ferret.db".into());
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{db_path}"))
        .expect("parse sqlite options")
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .expect("db connect");

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS cages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            location TEXT NOT NULL,
            cage_no TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            cycle_days INTEGER NOT NULL DEFAULT 14
        );
        CREATE TABLE IF NOT EXISTS cleans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            cage_id INTEGER NOT NULL REFERENCES cages(id),
            task_type TEXT NOT NULL,
            done_at TEXT NOT NULL,
            done_by TEXT NOT NULL
        );
        "#,
    )
    .execute(&pool)
    .await
    .expect("migrate");

    let (tx, _) = broadcast::channel(100);

    let state = AppState {
        pool,
        tx,
        admin_password: required_env("ADMIN_PASSWORD"),
        volunteer_pin: required_env("VOLUNTEER_PIN"),
    };

    let cors = CorsLayer::new()
        .allow_origin(HeaderValue::from_static("https://cage-tracker.spaceferret.dev"))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    let app = Router::new()
        .route("/api/cages", get(list_cages).post(create_cage))
        .route("/api/cages/:id", axum::routing::put(update_cage).delete(delete_cage))
        .route("/api/cleans", post(log_cleans))
        .route("/api/admin/login", post(admin_login))
        .route("/api/pin/check", post(pin_check))
        .route("/ws", get(ws_handler))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(Arc::new(state))
        .fallback_service(ServeDir::new("static"));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    tracing::info!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

/// Credentials travel in an HTTP header, so they must be plain ASCII.
fn required_env(name: &str) -> String {
    let value = std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set"));
    assert!(
        !value.is_empty() && value.chars().all(|c| c.is_ascii_graphic()),
        "{name} must be non-empty ASCII without spaces"
    );
    value
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    match bearer(headers) {
        Some(token) if token == state.admin_password => Ok(()),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

/// Admins may do anything a volunteer can.
fn require_volunteer(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    match bearer(headers) {
        Some(token) if token == state.volunteer_pin => Ok(()),
        _ => require_admin(state, headers),
    }
}

async fn list_cages(State(state): State<Arc<AppState>>) -> Result<Json<Vec<Cage>>, StatusCode> {
    // Cage numbers look like "10 W". The cast reads the leading number, so 2 sorts before 10.
    match sqlx::query_as::<_, Cage>(
        "SELECT c.id, c.location, c.cage_no, c.status, c.cycle_days,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id) AS last_clean,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'bedding') AS last_bedding,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'water') AS last_water,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'food') AS last_food,
                (SELECT done_by FROM cleans WHERE cage_id = c.id AND task_type = 'bedding' ORDER BY done_at DESC LIMIT 1) AS last_bedding_by,
                (SELECT done_by FROM cleans WHERE cage_id = c.id AND task_type = 'water' ORDER BY done_at DESC LIMIT 1) AS last_water_by,
                (SELECT done_by FROM cleans WHERE cage_id = c.id AND task_type = 'food' ORDER BY done_at DESC LIMIT 1) AS last_food_by
         FROM cages c
         ORDER BY CAST(c.cage_no AS INTEGER), c.cage_no, c.location",
    )
    .fetch_all(&state.pool)
    .await
    {
        Ok(cages) => Ok(Json(cages)),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn create_cage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<CageReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &headers)?;
    match sqlx::query(
        "INSERT INTO cages (location, cage_no, status, cycle_days) VALUES (?, ?, ?, ?)",
    )
    .bind(&req.location)
    .bind(&req.cage_no)
    .bind(req.status.unwrap_or("active".into()))
    .bind(req.cycle_days.unwrap_or(14))
    .execute(&state.pool)
    .await
    {
        Ok(_) => {
            broadcast(&state, "cages_changed");
            Ok(StatusCode::CREATED)
        }
        Err(_) => Err(StatusCode::BAD_REQUEST),
    }
}

async fn update_cage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(req): Json<CageReq>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &headers)?;
    // Omitted fields keep their stored value.
    match sqlx::query(
        "UPDATE cages SET location = ?, cage_no = ?, status = COALESCE(?, status),
                cycle_days = COALESCE(?, cycle_days) WHERE id = ?",
    )
        .bind(&req.location)
        .bind(&req.cage_no)
        .bind(req.status)
        .bind(req.cycle_days)
        .bind(id)
        .execute(&state.pool)
        .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            broadcast(&state, "cages_changed");
            Ok(StatusCode::OK)
        }
        Ok(_) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::BAD_REQUEST),
    }
}

async fn delete_cage(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<StatusCode, StatusCode> {
    require_admin(&state, &headers)?;
    match delete_cage_and_history(&state.pool, id).await {
        Ok(true) => {
            broadcast(&state, "cages_changed");
            Ok(StatusCode::OK)
        }
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(err) => {
            tracing::error!("delete cage {id}: {err}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// `cleans` references `cages`, so the history has to go first.
async fn delete_cage_and_history(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM cleans WHERE cage_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let result = sqlx::query("DELETE FROM cages WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() > 0)
}

async fn log_cleans(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<CleanReq>,
) -> Result<StatusCode, StatusCode> {
    require_volunteer(&state, &headers)?;
    let done_by = req.done_by.trim();
    if done_by.is_empty() || req.cage_ids.is_empty() || req.task_types.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    match insert_cleans(&state.pool, &req.cage_ids, &req.task_types, done_by).await {
        Ok(()) => {
            broadcast(&state, "cages_changed");
            Ok(StatusCode::OK)
        }
        Err(err) => {
            tracing::warn!("log cleans: {err}");
            Err(StatusCode::BAD_REQUEST)
        }
    }
}

/// Logs every task for every cage, or nothing if any insert fails.
async fn insert_cleans(
    pool: &SqlitePool,
    cage_ids: &[i64],
    task_types: &[TaskType],
    done_by: &str,
) -> Result<(), sqlx::Error> {
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await?;
    for cage_id in cage_ids {
        for task_type in task_types {
            sqlx::query("INSERT INTO cleans (cage_id, task_type, done_at, done_by) VALUES (?, ?, ?, ?)")
                .bind(cage_id)
                .bind(task_type)
                .bind(&now)
                .bind(done_by)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await
}

async fn admin_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginReq>,
) -> Result<Json<bool>, StatusCode> {
    if req.password == state.admin_password {
        Ok(Json(true))
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

async fn pin_check(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PinReq>,
) -> Result<Json<bool>, StatusCode> {
    if req.pin == state.volunteer_pin {
        Ok(Json(true))
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

async fn ws_handler(
    State(state): State<Arc<AppState>>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let mut rx = state.tx.subscribe();
    let (mut sender, mut receiver) = socket.split();
    tokio::spawn(async move {
        loop {
            let msg = match rx.recv().await {
                Ok(msg) => msg,
                // Missed some messages: any message makes the client refetch.
                Err(broadcast::error::RecvError::Lagged(_)) => "cages_changed".to_string(),
                Err(broadcast::error::RecvError::Closed) => break,
            };
            if sender.send(Message::Text(msg)).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(_)) = receiver.next().await {}
}

fn broadcast(state: &Arc<AppState>, msg: &str) {
    let _ = state.tx.send(msg.to_string());
}
