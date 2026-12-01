//! The same portable course envelope the web app imports and exports.
use crate::{
    Engine,
    error::{EngineError, Result},
};
use camp_core::ids::{prefixed_id, slugify};
use camp_core::{Course, CourseStatus, CurationMode, Validate, time};
use serde_json::{Value, json};
impl Engine {
    pub fn export_course(&self, id: &str) -> Result<Value> {
        let course = self.course(id)?;
        let mut value = serde_json::to_value(course)?;
        let c = value.as_object_mut().unwrap();
        for field in [
            "id",
            "slug",
            "status",
            "curation",
            "claims",
            "createdAt",
            "updatedAt",
            "error",
            "lastBuild",
        ] {
            c.remove(field);
        }
        for unit in c["units"].as_array_mut().unwrap() {
            unit.as_object_mut().unwrap().remove("id");
            for lesson in unit["lessons"].as_array_mut().unwrap() {
                lesson.as_object_mut().unwrap().remove("id");
                lesson.as_object_mut().unwrap().remove("citations");
                for ex in lesson["exercises"].as_array_mut().unwrap() {
                    ex["id"] = json!("");
                }
            }
        }
        Ok(json!({"format": "metaharness.course", "version": 1, "course": value}))
    }
    pub fn import_course(&self, bundle: Value) -> Result<Course> {
        if bundle["format"] != "metaharness.course" || bundle["version"] != 1 {
            return Err(EngineError::invalid(
                "Unsupported course file. Expected metaharness.course version 1.",
            ));
        }
        let mut value = bundle["course"].clone();
        let c = value
            .as_object_mut()
            .ok_or_else(|| EngineError::invalid("Missing course object"))?;
        let now = time::iso(time::now());
        c.insert("id".into(), json!(prefixed_id("crs", 10)));
        c.insert("slug".into(), json!("import"));
        c.insert("createdAt".into(), json!(now));
        c.insert("updatedAt".into(), json!(now));
        c.insert("claims".into(), json!([]));
        c.remove("error");
        c.remove("lastBuild");
        for unit in c
            .get_mut("units")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| EngineError::invalid("Missing units"))?
        {
            if !unit.is_object() {
                return Err(EngineError::invalid("Unit must be an object"));
            }
            unit["id"] = json!(prefixed_id("unt", 6));
            for lesson in unit["lessons"]
                .as_array_mut()
                .ok_or_else(|| EngineError::invalid("Missing lessons"))?
            {
                if !lesson.is_object() {
                    return Err(EngineError::invalid("Lesson must be an object"));
                }
                lesson["id"] = json!(prefixed_id("lsn", 6));
                lesson["citations"] = json!([]);
                for exercise in lesson["exercises"]
                    .as_array_mut()
                    .ok_or_else(|| EngineError::invalid("Missing exercises"))?
                {
                    if !exercise.is_object() {
                        return Err(EngineError::invalid("Exercise must be an object"));
                    }
                    exercise["id"] = json!(prefixed_id("exr", 10));
                }
            }
        }
        let mut course: Course = serde_json::from_value(value)?;
        course.slug = self.store.unique_slug(&slugify(&course.title, 80));
        course.curation = CurationMode::Manual;
        course.status = if course.authored_lessons() == course.total_lessons() {
            CourseStatus::Ready
        } else {
            CourseStatus::Authoring
        };
        course
            .check()
            .map_err(|e| EngineError::validation("course", e))?;
        let course = self.store.save_course(course)?;
        self.changed(&course);
        self.sync_graph()?;
        Ok(course)
    }
}
impl Engine {
    pub fn export_lesson(&self, id: &str, lesson_id: &str) -> Result<Value> {
        let course = self.course(id)?;
        let (_, lesson) = course
            .find_lesson(lesson_id)
            .ok_or_else(|| EngineError::not_found("Lesson missing"))?;
        let mut value = serde_json::to_value(lesson)?;
        value.as_object_mut().unwrap().remove("id");
        value.as_object_mut().unwrap().remove("citations");
        for ex in value["exercises"].as_array_mut().unwrap() {
            ex["id"] = json!("");
        }
        Ok(json!({"format":"metaharness.lesson","version":1,"lesson":value}))
    }
    pub fn import_lesson(&self, id: &str, unit_id: &str, bundle: Value) -> Result<Course> {
        if bundle["format"] != "metaharness.lesson" || bundle["version"] != 1 {
            return Err(EngineError::invalid("Unsupported lesson file."));
        }
        let mut value = bundle["lesson"].clone();
        if !value.is_object() {
            return Err(EngineError::invalid("Missing lesson object"));
        }
        value["id"] = json!(prefixed_id("lsn", 8));
        value["citations"] = json!([]);
        for ex in value["exercises"]
            .as_array_mut()
            .ok_or_else(|| EngineError::invalid("Missing exercises"))?
        {
            if !ex.is_object() {
                return Err(EngineError::invalid("Exercise must be an object"));
            }
            ex["id"] = json!(prefixed_id("exr", 10));
        }
        let mut lesson: camp_core::Lesson = serde_json::from_value(value)?;
        lesson
            .check()
            .map_err(|e| EngineError::validation("lesson", e))?;
        self.update(id, |c| {
            let unit = c
                .units
                .iter_mut()
                .find(|u| u.id == unit_id)
                .ok_or_else(|| EngineError::not_found("Unit missing"))?;
            unit.lessons.push(lesson);
            Ok(())
        })
    }
}
