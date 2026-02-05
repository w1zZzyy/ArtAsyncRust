use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rand::Rng;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{net::SocketAddr, sync::Arc, time::Instant};
use tokio::time::{sleep, Duration};
use tracing::{error, info};

// Секретный ключ и URL основного сервиса — как в оригинале.
const SERVICE_SECRET_KEY: &str = "a1b2c3d4e5f67890";
const MAIN_SERVICE_URL: &str = "http://localhost:8080";

#[derive(Clone)]
struct AppState {
    client: Client,
    main_service_url: String,
    service_key: String,
}

#[derive(Debug, Deserialize, Clone)]
struct AnalysisRequest {
    request_id: i64,
    factor_x: Option<f64>,
    factor_y: Option<f64>,
    description: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct AnalysisResult {
    request_id: i64,
    success: bool,
    analysis_result: Option<String>,
    confidence_score: Option<f64>,
    processing_time: f64,
    message: String,
}

async fn perform_analysis(request: &AnalysisRequest) -> AnalysisResult {
    let start = Instant::now();

    // Задержка 5-10 секунд
    let delay = rand::thread_rng().gen_range(5.0..10.0);
    info!("[perform_analysis] request_id={} sleeping {}s", request.request_id, delay);
    sleep(Duration::from_secs_f64(delay)).await;

    // Успех 80%
    let success = rand::thread_rng().gen_bool(0.8);

    if success {
        let mut base_score = 0.5;

        if let (Some(x), Some(y)) = (request.factor_x, request.factor_y) {
            let dx = x - 0.5;
            let dy = y - 0.5;
            let distance = (dx * dx + dy * dy).sqrt();
            base_score = (1.0 - distance).max(0.1);
        }

        let noise = rand::thread_rng().gen_range(-0.15..0.15);
        let mut confidence = (base_score + noise).clamp(0.0, 1.0);
        // Округлим до 4 знаков, как в Python
        confidence = (confidence * 10000.0).round() / 10000.0;

        let result_text = if confidence > 0.7 {
            "Отлично сбалансированная композиция"
        } else if confidence > 0.5 {
            "Хорошая композиция с небольшими отклонениями"
        } else if confidence > 0.3 {
            "Композиция требует корректировки"
        } else {
            "Нестандартная композиция, требуется экспертная оценка"
        }
        .to_string();

        AnalysisResult {
            request_id: request.request_id,
            success: true,
            analysis_result: Some(result_text),
            confidence_score: Some(confidence),
            processing_time: (start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            message: "Анализ успешно завершён".to_string(),
        }
    } else {
        AnalysisResult {
            request_id: request.request_id,
            success: false,
            analysis_result: None,
            confidence_score: None,
            processing_time: (start.elapsed().as_secs_f64() * 100.0).round() / 100.0,
            message: "Не удалось провести анализ: недостаточно данных или ошибка вычислений".to_string(),
        }
    }
}

async fn send_result_to_main_service(state: Arc<AppState>, result: AnalysisResult) {
    let url = format!("{}/api/internal/analysis-result", state.main_service_url);

    let payload = json!({
        "request_id": result.request_id,
        "success": result.success,
        "analysis_result": result.analysis_result,
        "confidence_score": result.confidence_score,
        "processing_time": result.processing_time,
        "message": result.message,
        "service_key": state.service_key,
    });

    match state.client.post(&url).json(&payload).send().await {
        Ok(resp) => {
            if resp.status().as_u16() == 200 {
                info!("[OK] Результат для заявки {} успешно отправлен", result.request_id);
            } else {
                let status = resp.status();
                match resp.text().await {
                    Ok(text) => error!("[ERROR] Ошибка отправки результата: {} - {}", status, text),
                    Err(e) => error!("[ERROR] Ошибка отправки результата: {} - (не удалось прочитать тело): {}", status, e),
                }
            }
        }
        Err(e) => {
            error!("[ERROR] Не удалось отправить результат в основной сервис: {}", e);
        }
    }
}

async fn process_analysis_task(state: Arc<AppState>, request: AnalysisRequest) {
    info!("[START] Начинаем анализ для заявки {}", request.request_id);
    let result = perform_analysis(&request).await;
    info!("[DONE] Анализ для заявки {} завершён: success={}", request.request_id, result.success);
    send_result_to_main_service(state, result).await;
}

async fn root_handler() -> impl IntoResponse {
    Json(json!({
        "service": "Art Analysis Async Service",
        "version": "1.0.0",
        "status": "running"
    }))
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "status": "healthy" }))
}

async fn start_analysis(
    State(state): State<Arc<AppState>>,
    Json(request): Json<AnalysisRequest>,
) -> impl IntoResponse {
    if request.request_id <= 0 {
        // НЕ вызываем .into_response(), возвращаем кортеж
        return (StatusCode::BAD_REQUEST, Json(json!({"detail": "Некорректный ID заявки"})));
    }

    // Клонируем request_id перед move
    let request_id = request.request_id;
    
    // Спавним фоновую задачу
    let s = state.clone();
    tokio::spawn(async move {
        process_analysis_task(s, request).await;
    });

    (StatusCode::ACCEPTED, Json(json!({
        "status": "accepted",
        "request_id": request_id,
        "message": "Анализ запущен. Результат будет отправлен в основной сервис через 5-10 секунд."
    })))
}

async fn analyze_sync(
    State(_state): State<Arc<AppState>>,
    Json(request): Json<AnalysisRequest>,
) -> impl IntoResponse {
    if request.request_id <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(AnalysisResult {
                request_id: request.request_id,
                success: false,
                analysis_result: None,
                confidence_score: None,
                processing_time: 0.0,
                message: "Некорректный ID заявки".to_string(),
            }),
        );
    }

    let result = perform_analysis(&request).await;
    (StatusCode::OK, Json(result))
}

#[tokio::main]
async fn main() {
    // Логирование
    tracing_subscriber::fmt::init();

    let client = Client::builder().timeout(Duration::from_secs(30)).build().unwrap();

    let state = Arc::new(AppState {
        client,
        main_service_url: MAIN_SERVICE_URL.to_string(),
        service_key: SERVICE_SECRET_KEY.to_string(),
    });

    let app = Router::new()
        .route("/", get(root_handler))
        .route("/health", get(health_handler))
        .route("/api/analyze", post(start_analysis))
        .route("/api/analyze/sync", post(analyze_sync))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 8090));
    info!("Listening on {}", addr);
    
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app)
        .await
        .unwrap();
}