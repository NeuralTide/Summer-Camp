use camp_widgets::WidgetInstance;
use camp_widgets::instance::{Event, Value};

fn counter() -> WidgetInstance {
    let spec = serde_json::from_value(serde_json::json!({
        "version": 1,
        "title": "Counter",
        "state": { "count": { "type": "int", "init": 0 } },
        "handlers": {
            "increment": "count += 1;",
            "fail": "count += 1; throw \"stop\";"
        },
        "root": { "type": "markdown", "text": "Count: {{count}}" }
    }))
    .unwrap();
    WidgetInstance::new(spec).unwrap()
}

#[test]
fn failed_handler_rolls_back_and_next_event_can_run() {
    let mut instance = counter();
    assert!(
        instance
            .dispatch(Event::Press {
                handler: "fail".into()
            })
            .is_err()
    );
    assert_eq!(instance.state()["count"], Value::Int(0));
    instance
        .dispatch(Event::Press {
            handler: "increment".into(),
        })
        .unwrap();
    assert_eq!(instance.state()["count"], Value::Int(1));
    instance.reset().unwrap();
    assert_eq!(instance.state()["count"], Value::Int(0));
}

#[test]
fn shipped_interactive_examples_validate_and_run(){
    let spec=camp_widgets::instance::check_widget(include_str!("../../../examples/widgets/line.widget.json")).unwrap();
    let mut widget=camp_widgets::WidgetInstance::new(spec).unwrap();
    widget.dispatch(Event::Input{bind:"a".into(),value:Value::Number(2.0)}).unwrap();
    assert_eq!(widget.sample_function("line",&[3.0]).unwrap(),[6.0]);
    let lecture=serde_json::from_str(include_str!("../../../examples/widgets/slope.lecture.json")).unwrap();
    let mut player=camp_widgets::LecturePlayer::new(lecture).unwrap();assert!(!player.play().is_empty());
}
