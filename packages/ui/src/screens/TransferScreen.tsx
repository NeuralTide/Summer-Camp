import { useRef, useState } from "react";
import { IconTransfer } from "../components/Icons";
import { api, ApiError } from "../lib/api";
import type { CourseBundle, CourseSummary } from "../lib/types";

interface Props {
  courses: CourseSummary[];
  onImported: (course: CourseSummary) => void;
}

function filename(title: string): string {
  const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  return `${slug || "course"}.course.json`;
}

export function TransferScreen({ courses, onImported }: Props) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [working, setWorking] = useState<string | null>(null);

  const download = async (course: CourseSummary) => {
    setWorking(course.id);
    setMessage(null);
    try {
      const bundle = await api.exportCourse(course.id);
      const url = URL.createObjectURL(new Blob([JSON.stringify(bundle, null, 2)], { type: "application/json" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = filename(course.title);
      link.click();
      URL.revokeObjectURL(url);
      setMessage(`Exported “${course.title}”.`);
    } catch (error) {
      setMessage(error instanceof ApiError ? error.message : "Couldn't export that course.");
    } finally {
      setWorking(null);
    }
  };

  const upload = async (file?: File) => {
    if (!file) return;
    setWorking("import");
    setMessage(null);
    try {
      const bundle = JSON.parse(await file.text()) as CourseBundle;
      const result = await api.importCourse(bundle);
      onImported(result.course);
    } catch (error) {
      setMessage(error instanceof ApiError ? error.message : "That is not a valid Summer Camp course file.");
    } finally {
      setWorking(null);
      if (inputRef.current) inputRef.current.value = "";
    }
  };

  return (
    <div className="page page--wide">
      <div className="pagehead">
        <div className="eyebrow">Portable course files</div>
        <h1>Import / Export</h1>
        <p>Move complete courses between Summer Camp installations. Learner progress and local IDs are not included.</p>
      </div>

      <div className="stack" style={{ maxWidth: 760 }}>
        <div className="card">
          <div className="eyebrow" style={{ marginBottom: 10 }}>Import a course</div>
          <p className="faint" style={{ margin: "0 0 14px", fontSize: 13.5 }}>
            Importing creates a new course. It never adds material to or replaces an existing course.
          </p>
          <input ref={inputRef} hidden type="file" accept="application/json,.json" onChange={(event) => void upload(event.target.files?.[0])} />
          <button className="btn btn--primary" disabled={working !== null} onClick={() => inputRef.current?.click()}>
            <IconTransfer size={16} />
            {working === "import" ? "Importing…" : "Choose course file"}
          </button>
        </div>

        <div className="card">
          <div className="eyebrow" style={{ marginBottom: 10 }}>Export a course</div>
          {courses.length === 0 ? (
            <p className="faint" style={{ margin: 0 }}>Create or import a course before exporting.</p>
          ) : (
            <div className="stack" style={{ gap: 8 }}>
              {courses.map((course) => (
                <div key={course.id} style={{ display: "flex", alignItems: "center", gap: 12 }}>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <strong>{course.title}</strong>
                    <div className="faint" style={{ fontSize: 12.5 }}>{course.authoredCount}/{course.lessonCount} lessons written</div>
                  </div>
                  <button className="btn btn--sm" disabled={working !== null} onClick={() => void download(course)}>
                    {working === course.id ? "Exporting…" : "Export"}
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {message && <div className="notice notice--info">{message}</div>}
      </div>
    </div>
  );
}
