//! Native MCP stdio transport and short-lived, course-scoped agent IPC.
use crate::{
    Engine,
    error::{EngineError, Result},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use camp_core::{Claim, CourseStatus, Source, Validate};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

#[derive(Clone)]
struct Grant {
    engine: Arc<Engine>,
    token: String,
    course_id: String,
    lesson_id: Option<String>,
}
pub struct Endpoint {
    pub url: String,
    pub token: String,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Endpoint {
    pub async fn start(
        engine: Arc<Engine>,
        course_id: &str,
        lesson_id: Option<String>,
    ) -> Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| EngineError::internal(e.to_string()))?;
        let url = format!(
            "http://{}/rpc",
            listener
                .local_addr()
                .map_err(|e| EngineError::internal(e.to_string()))?
        );
        let token = format!(
            "{}{}",
            camp_core::ids::prefixed_id("cap", 32),
            camp_core::ids::prefixed_id("", 32)
        );
        let state = Grant {
            engine,
            token: token.clone(),
            course_id: course_id.into(),
            lesson_id,
        };
        let router = Router::new().route("/rpc", post(rpc)).with_state(state);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self { url, token, task })
    }
}
async fn rpc(
    State(grant): State<Grant>,
    headers: HeaderMap,
    Json(input): Json<Value>,
) -> std::result::Result<Json<Value>, (StatusCode, String)> {
    if headers.get("authorization").and_then(|h| h.to_str().ok())
        != Some(format!("Bearer {}", grant.token).as_str())
    {
        return Err((StatusCode::UNAUTHORIZED, "Invalid capability".into()));
    }
    match call(
        &grant,
        input["name"].as_str().unwrap_or(""),
        input["arguments"].clone(),
    )
    .await
    {
        Ok(value) => Ok(Json(
            json!({"content":[{"type":"text", "text": serde_json::to_string_pretty(&value).unwrap()}]}),
        )),
        Err(e) => Ok(Json(
            json!({"isError":true, "content":[{"type":"text", "text":e.to_string()}]}),
        )),
    }
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| EngineError::invalid(format!("Missing {key}")))
}
async fn call(g: &Grant, name: &str, args: Value) -> Result<Value> {
    if args
        .get("courseId")
        .and_then(Value::as_str)
        .is_some_and(|id| id != g.course_id)
    {
        return Err(EngineError::invalid(
            "This run can access only its assigned course.",
        ));
    }
    let engine = &g.engine;
    match name {
        "course_get" => {
            let mut value = serde_json::to_value(engine.course(&g.course_id)?)?;
            if args["includeContent"] != true {
                for unit in value["units"].as_array_mut().unwrap() {
                    for lesson in unit["lessons"].as_array_mut().unwrap() {
                        lesson.as_object_mut().unwrap().remove("notes");
                        lesson.as_object_mut().unwrap().remove("exercises");
                    }
                }
            }
            Ok(value)
        }
        "progress_get" => Ok(serde_json::to_value(camp_core::course_progress(
            &engine.course(&g.course_id)?,
            &engine.store.progress(camp_core::time::now()),
            camp_core::time::now(),
        ))?),
        "course_plan" => {
            if g.lesson_id.is_some() {
                return Err(EngineError::invalid("This is a lesson-only run."));
            }
            let course = engine.plan(&g.course_id, serde_json::from_value(args)?)?;
            Ok(
                json!({"lessons":course.units.iter().flat_map(|u| u.lessons.iter().map(|l| json!({"id":l.id,"unit":u.title,"title":l.title}))).collect::<Vec<_>>()}),
            )
        }
        "source_add" => {
            let source = Source {
                url: Some(required(&args, "url")?.into()),
                title: required(&args, "title")?.into(),
                note: None,
            };
            if !(source.url.as_ref().unwrap().starts_with("https://")
                || source.url.as_ref().unwrap().starts_with("http://"))
            {
                return Err(EngineError::invalid("A source must be an HTTP URL."));
            }
            let archive = crate::archiver::fetch_archive(&reqwest::Client::new(), &source).await;
            engine
                .store
                .save_archives(&g.course_id, vec![archive.clone()])?;
            if !archive.ok {
                return Err(EngineError::invalid(
                    archive
                        .failure
                        .unwrap_or_else(|| "Source unreadable".into()),
                ));
            }
            engine.update(&g.course_id, |c| {
                if !c.sources.iter().any(|s| s.url == source.url) {
                    c.sources.push(source);
                }
                Ok(())
            })?;
            let limit = args["limit"].as_u64().unwrap_or(40000).clamp(1000, 80000) as usize;
            Ok(
                json!({"url":archive.url,"text":archive.text.chars().take(limit).collect::<String>(),"passages":archive.passages,"chars":archive.text.chars().count()}),
            )
        }
        "research_note" => {
            let archives = engine.store.get_archives(&g.course_id);
            let mut claims = Vec::new();
            for raw in args["claims"].as_array().into_iter().flatten() {
                let source_url = required(raw, "sourceUrl")?;
                let archive = archives
                    .iter()
                    .find(|a| a.ok && a.url == source_url)
                    .ok_or_else(|| {
                        EngineError::invalid("Archive the source with source_add first.")
                    })?;
                let quote = raw["quote"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| {
                        raw["passageId"].as_str().and_then(|id| {
                            archive
                                .passages
                                .as_ref()?
                                .iter()
                                .find(|p| p.id == id)
                                .map(|p| archive.text[p.start..p.end].to_owned())
                        })
                    })
                    .ok_or_else(|| EngineError::invalid("Give quote or passageId"))?;
                let location = camp_core::locate_quote(&archive.text, &quote, None)
                    .ok_or_else(|| EngineError::invalid("Quote not found in archived source"))?;
                if location.kind != camp_core::archive::CitationKind::Verbatim {
                    return Err(EngineError::invalid(
                        "Copy the quote verbatim from source_add.",
                    ));
                }
                let mut claim = Claim {
                    id: camp_core::ids::prefixed_id("clm", 8),
                    text: required(raw, "text")?.into(),
                    source_url: source_url.into(),
                    quote,
                    passage_id: raw["passageId"].as_str().map(str::to_owned),
                };
                claim
                    .check()
                    .map_err(|e| EngineError::validation("claim", e))?;
                claims.push(claim);
            }
            let course = engine.update(&g.course_id, |c| {
                if args["append"] == false {
                    c.claims.clear();
                    c.research_notes.clear();
                }
                c.claims.extend(claims);
                if let Some(notes) = args["notes"].as_str() {
                    if !c.research_notes.is_empty() {
                        c.research_notes.push_str("\n\n");
                    }
                    c.research_notes.push_str(notes);
                }
                Ok(())
            })?;
            Ok(json!({"claims":course.claims}))
        }
        "lesson_write" => {
            let id = required(&args, "lessonId")?;
            if g.lesson_id.as_deref() != Some(id) {
                return Err(EngineError::invalid(
                    "Write only the lesson assigned to this run.",
                ));
            }
            let course =
                engine.write_lesson(&g.course_id, id, serde_json::from_value(args.clone())?)?;
            Ok(json!({"remaining":course.total_lessons()-course.authored_lessons(),"written":id}))
        }
        "course_status" => {
            // The coordinator owns final status; a lesson worker cannot end another worker's job.
            if g.lesson_id.is_some() {
                return Ok(json!({"ok":true,"message":"Coordinator manages final course status."}));
            }
            let status: CourseStatus = serde_json::from_value(args["status"].clone())?;
            let course = engine.update(&g.course_id, |c| {
                c.status = status;
                c.error = args["error"].as_str().map(str::to_owned);
                Ok(())
            })?;
            Ok(json!({"status":course.status}))
        }
        _ => Err(EngineError::not_found("Unknown tool")),
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required})
}
/// Tool schemas are sent to agent CLIs over standard MCP; no Node sidecar.
pub fn tools() -> Value {
    let text = json!({"type":"string"});
    let source = object(json!({"title":text,"url":text,"note":text}), &["title"]);
    let lesson = object(
        json!({"title":text,"objective":text,"kind":{"enum":["concept","practice","checkpoint"]},"blueprint":{"type":"object","properties":{"summary":text,"keyPoints":{"type":"array","items":text},"prerequisites":{"type":"array","items":text}},"required":["summary","keyPoints"]}}),
        &["title", "objective"],
    );
    let unit = object(
        json!({"title":text,"description":text,"lessons":{"type":"array","minItems":1,"items":lesson}}),
        &["title", "lessons"],
    );
    let exercise = object(
        json!({"type":{"enum":["multiple_choice","multi_select","true_false","fill_blank","match_pairs","order_sequence","categorize","short_answer","flashcard"]},"prompt":text,"explanation":text,"hint":text,"difficulty":{"type":"integer","minimum":1,"maximum":5},"tags":{"type":"array","items":text},"choices":{"type":"array","items":text},"answer":{},"answers":{"type":"array","items":text},"blanks":{"type":"array","items":object(json!({"accepted":{"type":"array","items":text}}), &["accepted"])},"wordBank":{"type":"array","items":text},"pairs":{"type":"array","items":object(json!({"left":text,"right":text}), &["left","right"])},"items":{"type":"array"},"categories":{"type":"array","items":text},"keyPoints":{"type":"array","items":text},"exemplar":text,"minWords":{"type":"integer"},"back":text}),
        &["type", "prompt"],
    );
    let definitions = [
        (
            "course_get",
            "Read the assignment and generated lesson IDs FIRST. includeContent returns authored notes/exercises.",
            object(json!({"includeContent":{"type":"boolean"}}), &[]),
        ),
        (
            "progress_get",
            "Read learner progress and weak areas.",
            object(json!({}), &[]),
        ),
        (
            "course_plan",
            "Save the COMPLETE course outline once. Dependency order, concrete learning objectives, and blueprint {summary,keyPoints,prerequisites} for every lesson. End each unit with a checkpoint. Returns generated IDs.",
            object(
                json!({"title":text,"description":text,"level":{"enum":["beginner","intermediate","advanced"]},"color":text,"units":{"type":"array","minItems":1,"items":unit},"sources":{"type":"array","items":source}}),
                &["title", "units"],
            ),
        ),
        (
            "source_add",
            "Archive a source and read its text. Quote THIS copy in research_note; quotes are checked.",
            object(
                json!({"url":text,"title":text,"limit":{"type":"integer"}}),
                &["url", "title"],
            ),
        ),
        (
            "research_note",
            "Record verified facts with supporting verbatim quotes or passageId from source_add. Returns claim IDs for lesson citations.",
            object(
                json!({"notes":text,"append":{"type":"boolean"},"claims":{"type":"array","items":object(json!({"text":text,"sourceUrl":text,"quote":text,"passageId":text}), &["text","sourceUrl"])}}),
                &[],
            ),
        ),
        (
            "lesson_write",
            "Write only the assigned lesson. Teach in short markdown blocks with worked examples; every prose block cites claim IDs when research exists. Supply varied exercises with explanations: multiple_choice {choices,answer}; multi_select {choices,answers}; true_false {answer:boolean}; fill_blank {blanks:[{accepted:[string]}],wordBank?}; match_pairs {pairs:[{left,right}]}; order_sequence {items:[string] IN CORRECT ORDER}; categorize {categories,items:[{text,category}]}; short_answer {keyPoints,exemplar,minWords}; flashcard {back}. Never assign exercise IDs.",
            object(
                json!({"lessonId":text,"blocks":{"type":"array","items":object(json!({"markdown":text,"cites":{"type":"array","items":text}}), &["markdown"])},"exercises":{"type":"array","minItems":1,"items":exercise}}),
                &["lessonId", "blocks", "exercises"],
            ),
        ),
        (
            "course_status",
            "Report authoring status or failure.",
            object(
                json!({"status":{"enum":["authoring","ready","failed"]},"error":text}),
                &["status"],
            ),
        ),
    ];
    json!({"tools":definitions.into_iter().map(|(name,description,input_schema)| json!({"name":name,"description":description,"inputSchema":input_schema})).collect::<Vec<_>>()})
}
/// Run via `summer-camp mcp`. Stdout contains JSON-RPC only.
pub async fn stdio() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("SUMMER_CAMP_RPC").ok();
    let token = std::env::var("SUMMER_CAMP_TOKEN").unwrap_or_default();
    let standalone=crate::standalone::Standalone::default();
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let client = reqwest::Client::new();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(id) = request.get("id") else {
            continue;
        };
        let result: std::result::Result<Value, String> = match request["method"]
            .as_str()
            .unwrap_or("")
        {
            "initialize" => Ok(
                json!({"protocolVersion":"2024-11-05","serverInfo":{"name":"metaharness","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}}),
            ),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(if url.is_some(){tools()}else{standalone.tools()}),
            "tools/call" => if let Some(url)=&url {match client.post(url).bearer_auth(&token).json(&request["params"]).send().await {Ok(r)=>r.json::<Value>().await.map_err(|e|e.to_string()),Err(e)=>Err(e.to_string())}}
                else {match standalone.call(request["params"]["name"].as_str().unwrap_or(""),request["params"]["arguments"].clone()){Ok(value)=>Ok(json!({"content":[{"type":"text","text":serde_json::to_string_pretty(&value).unwrap()}]})),Err(e)=>Ok(json!({"isError":true,"content":[{"type":"text","text":e.to_string()}]}))}},
            _ => Err("Unknown method".into()),
        };
        let response = match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(message) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":message}})
            }
        };
        stdout.write_all(format!("{response}\n").as_bytes()).await?;
        stdout.flush().await?;
    }
    Ok(())
}
