use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;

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
    status: String, // "active" | "empty"
    cycle_days: i64,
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
    dotenvy::dotenv().ok();

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite:ferret.db")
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

    let app = Router::new()
        .route("/api/cages", get(list_cages).post(create_cage))
        .route("/api/cages/{id}", axum::routing::delete(delete_cage))
        .route("/api/cages/{id}/clean", post(log_clean))
        .route("/api/admin/login", post(admin_login))
        .route("/api/pin/check", post(pin_check))
        .route("/ws", get(ws_handler))
        .layer(CorsLayer::permissive())
        .with_state(Arc::new(state));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    println!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

async fn list_cages(State(state): State<Arc<AppState>>) -> Json<Vec<Cage>> {
    let cages = sqlx::query_as::<_, Cage>("SELECT * FROM cages ORDER BY location, cage_no")
        .fetch_all(&state.pool)
        .await
        .unwrap();
    Json(cages)
}

async fn create_cage(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CageReq>,
) -> impl IntoResponse {
    sqlx::query(
        "INSERT INTO cages (location, cage_no, status, cycle_days) VALUES (?, ?, ?, ?)",
    )
    .bind(&req.location)
    .bind(&req.cage_no)
    .bind(req.status.unwrap_or("active".into()))
    .bind(req.cycle_days.unwrap_or(14))
    .execute(&state.pool)
    .await
    .unwrap();
    broadcast(&state, "cages_changed");
    axum::http::StatusCode::CREATED
}

async fn delete_cage(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    sqlx::query("DELETE FROM cages WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await
        .unwrap();
    broadcast(&state, "cages_changed");
    axum::http::StatusCode::OK
}

async fn log_clean(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(cage_id): axum::extract::Path<i64>,
    Json(req): Json<CleanReq>,
) -> impl IntoResponse {
    let now = Utc::now().to_rfc3339();
    sqlx::query("INSERT INTO cleans (cage_id, task_type, done_at, done_by) VALUES (?, ?, ?, ?)")
        .bind(cage_id)
        .bind(&req.task_type)
        .bind(&now)
        .bind(&req.done_by)
        .execute(&state.pool)
        .await
        .unwrap();
    broadcast(&state, &format!("cleaned:{cage_id}:{now}"));
    axum::http::StatusCode::OK
}

async fn admin_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginReq>,
) -> Result<Json<bool>, axum::http::StatusCode> {
    if req.password == state.admin_password {
        Ok(Json(true))
    } else {
        Err(axum::http::StatusCode::UNAUTHORIZED)
    }
}

async fn pin_check(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PinReq>,
) -> Result<Json<bool>, axum::http::StatusCode> {
    if req.pin == state.volunteer_pin {
        Ok(Json(true))
    } else {
        Err(axum::http::StatusCode::UNAUTHORIZED)
    }
}

async fn ws_handler(
    State(state): State<Arc<AppState>>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: Arc<AppState>) {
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
