import { useEffect, useState } from "react";
import { ScanSearch } from "lucide-react";
import { api, message } from "./api";
import { t as ui } from "./i18n";
import { GlideSelect } from "./GlideSelect";
import { SettingsSection } from "./SettingsSection";
import {
  OFFICE_ENGINE_CHANGED,
  officeEngineKey,
  officeEngineNames,
  type OfficeEngine,
} from "./office-engines";

export function OfficeEngineSettings() {
  const [engines, setEngines] = useState<OfficeEngine[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [preferences, setPreferences] = useState<Record<string, string>>({});
  async function detect() {
    setLoading(true);
    setError("");
    try {
      const result = await api<{ engines: OfficeEngine[] }>("office.engines");
      setEngines(result.engines);
      setPreferences(
        Object.fromEntries(
          ["word", "excel", "powerpoint"].map((kind) => [
            kind,
            localStorage.getItem(officeEngineKey(kind)) || "",
          ]),
        ),
      );
      window.dispatchEvent(new Event(OFFICE_ENGINE_CHANGED));
    } catch (e) {
      setError(message(e));
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => {
    void detect();
  }, []);
  return (
    <SettingsSection
      title={ui("Office 预览引擎")}
      className="office-engine-settings"
    >
      {["word", "excel", "powerpoint"].map((kind, index) => {
        const available = engines.filter((e) => e.kind === kind);
        const value =
          available.find((e) => e.engine === preferences[kind])?.engine ||
          available[0]?.engine ||
          "";
        return (
          <div className="setting-row" key={kind}>
            <div>
              <strong>{["Word", "Excel", "PowerPoint"][index]}</strong>
            </div>
            <GlideSelect
              value={value}
              options={
                available.length
                  ? available.map((e) => ({
                      value: e.engine,
                      label: officeEngineNames[e.engine] || e.engine,
                    }))
                  : [
                      {
                        value: "",
                        label: loading
                          ? ui("正在检测本机预览引擎…")
                          : ui("未检测到可用引擎"),
                      },
                    ]
              }
              disabled={loading || !available.length}
              ariaLabel={
                ["Word", "Excel", "PowerPoint"][index] + " · " + ui("预览引擎")
              }
              onChange={(value) => {
                localStorage.setItem(officeEngineKey(kind), value);
                setPreferences((current) => ({ ...current, [kind]: value }));
                window.dispatchEvent(new Event(OFFICE_ENGINE_CHANGED));
              }}
            />
          </div>
        );
      })}
      <div className="settings-buttons">
        <button
          className="button quiet"
          disabled={loading}
          onClick={() => void detect()}
        >
          <ScanSearch size={14} />
          {ui("检测引擎")}
        </button>
        <button
          className="button"
          onClick={() =>
            void api("office.component").catch((e) => setError(message(e)))
          }
        >
          {ui("按需安装增强预览组件")}
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      {!loading && !error && !engines.length && (
        <p>
          {ui(
            "未检测到可用预览引擎。安装 Microsoft Office、WPS Office 或 LibreOffice 后重新检测。",
          )}
        </p>
      )}
    </SettingsSection>
  );
}
