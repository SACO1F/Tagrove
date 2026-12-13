import { ArrowRight, FileText, Folder, Tags, LoaderCircle } from "lucide-react";
import { t as ui } from "./i18n";
import "./project-composer.css";

type Props = {
  name: string;
  goal: string;
  busy: boolean;
  setName: (value: string) => void;
  setGoal: (value: string) => void;
  onCreate: () => void;
  onCancel: () => void;
};

// Match projects.create's Unicode scalar count and UTF-8 byte limit.
export function ProjectComposer({
  name,
  goal,
  busy,
  setName,
  setGoal,
  onCreate,
  onCancel,
}: Props) {
  const count = Array.from(name.trim()).length;
  const longGoal = new TextEncoder().encode(goal).length > 16384;
  const disabled = busy || !count || count > 120 || longGoal;
  return (
    <form
      className="project-editor project-create"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled) onCreate();
      }}
    >
      <div className="project-fields">
        <h2>{ui("新建项目")}</h2>
        <label>
          <span>
            {ui("项目名称")}
            <small aria-hidden="true">{count} / 120</small>
          </span>
          <input
            aria-label={ui("项目名称")}
            autoFocus
            required
            maxLength={240}
            placeholder={ui("例如，江畔建筑调研")}
            value={name}
            disabled={busy}
            aria-invalid={count > 120}
            onChange={(e) => setName(e.target.value)}
          />
          {count > 120 && (
            <em role="alert">{ui("项目名称不能超过 120 个字符。")}</em>
          )}
        </label>
        <label>
          <span>
            {ui("项目目标")}
            <small>{ui("选填")}</small>
          </span>
          <textarea
            aria-label={ui("项目目标")}
            rows={4}
            disabled={busy}
            value={goal}
            aria-invalid={longGoal}
            onChange={(e) => setGoal(e.target.value)}
            placeholder={ui("记录你想解决的问题，或需要收集的资料。")}
          />
          {longGoal && (
            <em role="alert">{ui("项目目标超过 16 KiB，请缩短内容。")}</em>
          )}
        </label>
        <div className="project-actions">
          <button
            type="button"
            className="button quiet"
            disabled={busy}
            onClick={onCancel}
          >
            {ui("取消")}
          </button>
          <button type="submit" className="button primary" disabled={disabled}>
            {ui("创建项目")}
            {busy ? (
              <LoaderCircle className="spin" size={16} />
            ) : (
              <ArrowRight size={16} />
            )}
          </button>
        </div>
      </div>
      <div className="project-sketch" aria-hidden="true">
        <div>
          <svg viewBox="0 0 320 300" fill="none">
            <path d="M160 150L64 62M160 150L262 86M160 150L126 254" />
            <circle cx="160" cy="150" r="75" strokeDasharray="2 6" />
          </svg>
          <i>
            <Folder size={20} />
          </i>
          <i>
            <Tags size={19} />
          </i>
          <i>
            <FileText size={20} />
          </i>
          <strong>
            <span>{name.trim() || ui("新建项目")}</span>
          </strong>
        </div>
        <small>{ui("项目图谱预览")}</small>
      </div>
    </form>
  );
}
