use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    http::StatusCode,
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
use axum::http::{HeaderValue, Method};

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
}

#[derive(Serialize, sqlx::FromRow)]
struct Clean {
    id: i64,
    cage_id: i64,
    task_type: String,
    done_at: String,
    done_by: String,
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
    task_type: String,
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
        admin_password: std::env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "admin".into()),
        volunteer_pin: std::env::var("VOLUNTEER_PIN").unwrap_or_else(|_| "1234".into()),
    };

    

    let cors = CorsLayer::new()
    .allow_origin(HeaderValue::from_static("https://cage-tracker.spaceferret.dev"))
    .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
    .allow_headers([axum::http::header::CONTENT_TYPE]);

    let app = Router::new()
        .route("/api/cages", get(list_cages).post(create_cage))
        .route("/api/cages/:id", axum::routing::put(update_cage).delete(delete_cage))
        .route("/api/cages/:id/clean", post(log_clean))
        .route("/api/admin/login", post(admin_login))
        .route("/api/pin/check", post(pin_check))
        .route("/ws", get(ws_handler))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(Arc::new(state))
        .fallback_service(ServeDir::new("static"));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    println!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

async fn list_cages(State(state): State<Arc<AppState>>) -> Result<Json<Vec<Cage>>, StatusCode> {
    match sqlx::query_as::<_, Cage>(
        "SELECT c.id, c.location, c.cage_no, c.status, c.cycle_days,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id) AS last_clean,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'bedding') AS last_bedding,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'water') AS last_water,
                (SELECT MAX(done_at) FROM cleans WHERE cage_id = c.id AND task_type = 'food') AS last_food
         FROM cages c ORDER BY c.cage_no, c.location",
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
    Json(req): Json<CageReq>,
) -> Result<StatusCode, StatusCode> {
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
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(req): Json<CageReq>,
) -> Result<StatusCode, StatusCode> {
    match sqlx::query("UPDATE cages SET location = ?, cage_no = ?, status = ?, cycle_days = ? WHERE id = ?")
        .bind(&req.location)
        .bind(&req.cage_no)
        .bind(req.status.unwrap_or("active".into()))
        .bind(req.cycle_days.unwrap_or(14))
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
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<StatusCode, StatusCode> {
    match sqlx::query("DELETE FROM cages WHERE id = ?")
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

async fn log_clean(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(cage_id): axum::extract::Path<i64>,
    Json(req): Json<CleanReq>,
) -> Result<StatusCode, StatusCode> {
    let now = Utc::now().to_rfc3339();
    match sqlx::query("INSERT INTO cleans (cage_id, task_type, done_at, done_by) VALUES (?, ?, ?, ?)")
        .bind(cage_id)
        .bind(&req.task_type)
        .bind(&now)
        .bind(&req.done_by)
        .execute(&state.pool)
        .await
    {
        Ok(_) => {
            broadcast(&state, &format!("cleaned:{cage_id}:{now}"));
            Ok(StatusCode::OK)
        }
        Err(_) => Err(StatusCode::BAD_REQUEST),
    }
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
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(_)) = receiver.next().await {}
}

fn broadcast(state: &Arc<AppState>, msg: &str) {
    let _ = state.tx.send(msg.to_string());
}
