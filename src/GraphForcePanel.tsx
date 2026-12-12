import { useId } from "react";
import {
  SlidersHorizontal,
  ChevronDown,
  Pause,
  Play,
  RotateCcw,
} from "lucide-react";
import { t as ui, tf } from "./i18n";
import type { ForceSettings } from "./graphPhysics";

const groups = [
  {
    label: "布局尺度",
    controls: [
      {
        key: "center",
        label: "向心力",
        hint: "控制整体聚拢程度",
        min: 0,
        max: 1,
        step: 0.01,
      },
      {
        key: "distance",
        label: "连线距离",
        hint: "控制相连节点的间距",
        min: 50,
        max: 600,
        step: 10,
      },
    ],
  },
  {
    label: "节点联动",
    controls: [
      {
        key: "repel",
        label: "排斥力",
        hint: "控制节点之间的排斥",
        min: 0,
        max: 30,
        step: 0.5,
      },
      {
        key: "link",
        label: "连接力",
        hint: "控制相连节点的牵引",
        min: 0,
        max: 1,
        step: 0.01,
      },
    ],
  },
] as const;
const display = (value: number) => Number(value.toFixed(2)).toString();
export function GraphForcePanel({
  settings,
  tune,
  paused,
  onPause,
  onReset,
}: {
  settings: ForceSettings;
  tune: (key: keyof ForceSettings, value: number) => void;
  paused: boolean;
  onPause: () => void;
  onReset: () => void;
}) {
  const uid = useId();
  return (
    <details className="graph-force-panel nodrag nowheel" data-paused={paused}>
      <summary>
        <SlidersHorizontal size={15} />
        <span>{ui("物理参数")}</span>
        <small>{ui(paused ? "已暂停" : "自动模拟")}</small>
        <ChevronDown size={14} className="graph-force-chevron" />
      </summary>
      <div className="graph-force-body">
        {groups.map((group) => (
          <fieldset key={group.label}>
            <legend>{ui(group.label)}</legend>
            {group.controls.map((control) => {
              const value = settings[control.key],
                id = uid + control.key;
              const commit = (raw: string) => {
                if (!raw.trim()) return;
                const number = Number(raw);
                if (Number.isFinite(number))
                  tune(
                    control.key,
                    Math.max(control.min, Math.min(control.max, number)),
                  );
              };
              return (
                <div className="graph-force-control" key={control.key}>
                  <div className="graph-force-value">
                    <label htmlFor={id}>{ui(control.label)}</label>
                    <input
                      key={control.key + value}
                      type="number"
                      aria-label={tf("{0}数值", ui(control.label))}
                      min={control.min}
                      max={control.max}
                      step={control.step}
                      defaultValue={display(value)}
                      onBlur={(event) => {
                        commit(event.currentTarget.value);
                        event.currentTarget.value = display(
                          settings[control.key],
                        );
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") event.currentTarget.blur();
                        if (event.key === "Escape") {
                          event.currentTarget.value = display(value);
                          event.currentTarget.blur();
                        }
                      }}
                    />
                  </div>
                  <input
                    id={id}
                    type="range"
                    aria-label={ui(control.label)}
                    min={control.min}
                    max={control.max}
                    step={control.step}
                    value={value}
                    onChange={(event) =>
                      tune(control.key, Number(event.target.value))
                    }
                  />
                  <p>{ui(control.hint)}</p>
                </div>
              );
            })}
          </fieldset>
        ))}
        <div className="graph-force-actions">
          <button className="button" onClick={onPause}>
            {paused ? <Play size={14} /> : <Pause size={14} />}
            <span>{ui(paused ? "继续模拟" : "暂停模拟")}</span>
          </button>
          <button className="button" onClick={onReset}>
            <RotateCcw size={14} />
            <span>{ui("恢复默认")}</span>
          </button>
        </div>
      </div>
    </details>
  );
}
