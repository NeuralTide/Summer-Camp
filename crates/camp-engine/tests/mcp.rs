use camp_core::{BuildConfig, CourseLevel, CurationMode};
use camp_engine::{Engine, mcp::Endpoint};
use serde_json::{Value, json};
use std::sync::Arc;
async fn tool(endpoint: &Endpoint, name: &str, arguments: Value) -> Value {
    reqwest::Client::new()
        .post(&endpoint.url)
        .bearer_auth(&endpoint.token)
        .json(&json!({"name":name,"arguments":arguments}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}
#[tokio::test]
async fn capabilities_scope_courses_and_lesson_writes() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let course = engine
        .create_course(
            "Physics",
            CourseLevel::Beginner,
            BuildConfig::default(),
            CurationMode::Auto,
        )
        .unwrap();
    let endpoint = Endpoint::start(engine.clone(), &course.id, None)
        .await
        .unwrap();
    let unauthorized = reqwest::Client::new()
        .post(&endpoint.url)
        .json(&json!({"name":"course_get","arguments":{}}))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), 401);
    assert_eq!(
        tool(&endpoint, "course_get", json!({"courseId":"someone-else"})).await["isError"],
        true
    );
    let plan=tool(&endpoint,"course_plan",json!({"title":"Physics","units":[{"title":"Motion","lessons":[{"title":"Speed","objective":"Compute speed"}]}]})).await;
    assert!(plan.get("isError").is_none(), "{plan}");
    let course = engine.course(&course.id).unwrap();
    let lesson = &course.units[0].lessons[0].id;
    let input = json!({"lessonId":lesson,"blocks":[{"markdown":"Speed equals distance divided by time."}],"exercises":(0..3).map(|_|json!({"type":"true_false","prompt":"Speed is distance per time.","answer":true})).collect::<Vec<_>>()});
    assert_eq!(
        tool(&endpoint, "lesson_write", input.clone()).await["isError"],
        true
    );
    let worker = Endpoint::start(engine.clone(), &course.id, Some(lesson.clone()))
        .await
        .unwrap();
    assert!(
        tool(&worker, "lesson_write", input)
            .await
            .get("isError")
            .is_none()
    );
    assert!(engine.course(&course.id).unwrap().units[0].lessons[0].authored);
    assert_eq!(
        tool(&worker, "course_plan", json!({})).await["isError"],
        true
    );
}
#[tokio::test]
async fn stdio_mcp_speaks_json_rpc_without_node() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let course = engine
        .create_course(
            "History",
            CourseLevel::Beginner,
            BuildConfig::default(),
            CurationMode::Review,
        )
        .unwrap();
    let endpoint = Endpoint::start(Arc::clone(&engine), &course.id, None)
        .await
        .unwrap();
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_camp-mcp"))
        .env("SUMMER_CAMP_RPC", &endpoint.url)
        .env("SUMMER_CAMP_TOKEN", &endpoint.token)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
    for (id, method, params) in [
        (1, "initialize", json!({})),
        (2, "tools/list", json!({})),
        (3, "tools/call", json!({"name":"course_get","arguments":{}})),
    ] {
        stdin
            .write_all(
                format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let line = tokio::time::timeout(std::time::Duration::from_secs(5), stdout.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        assert!(response.get("error").is_none(), "{response}");
        if id == 2 {
            assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 7);
        }
        if id == 3 {
            assert!(
                response["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("History")
            );
        }
    }
    drop(stdin);
    assert!(child.wait().await.unwrap().success());
}
