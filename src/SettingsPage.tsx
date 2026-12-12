import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  Settings,
  FolderOpen,
  Search,
  Sparkles,
  Globe,
  Shield,
  Activity,
  Network,
} from "lucide-react";
import { t as ui } from "./i18n";
import "./settings-page.css";
const groups = [
  ["general", "通用与外观", "语言、主题与日常操作", Settings],
  ["projects", "项目设置", "图谱与项目交互", Network],
  ["files", "资料与阅读", "导入、文件位置与预览缓存", FolderOpen],
  ["search", "搜索与索引", "正文索引与语义检索服务", Search],
  ["ai", "AI 与识别", "标签建议与离线 OCR", Sparkles],
  ["capture", "浏览器采集", "Chrome 与 Edge 的本机连接", Globe],
  ["data", "数据与隐私", "查看记录、备份恢复与资料交接", Shield],
  ["advanced", "诊断与高级", "本地数据目录、诊断与版本信息", Activity],
] as const;
const SettingsActivity = createContext(true);
export function useSettingsPolling() {
  const active = useContext(SettingsActivity);
  const ref = useRef(active);
  ref.current = active;
  return ref;
}
export const ExpandedSettings = createContext(false);
const GroupContext = createContext({
  selected: "general",
  visited: new Set(["general"]),
  active: true,
});
export function SettingsGroup({
  name,
  children,
}: {
  name: string;
  children: ReactNode;
}) {
  const { selected, visited, active } = useContext(GroupContext);
  if (!visited.has(name)) return null;
  return (
    <div
      className="settings-page-group"
      hidden={selected !== name}
      inert={selected !== name}
    >
      <SettingsActivity.Provider value={active && selected === name}>
        {children}
      </SettingsActivity.Provider>
    </div>
  );
}
export function SettingsPage({
  children,
  request,
  returnAction,
  active = true,
}: {
  children: ReactNode;
  active?: boolean;
  request?: { group: string; sequence: number };
  returnAction?: () => void;
}) {
  const [selected, setSelected] = useState(request?.group ?? "general");
  const [visited, setVisited] = useState(
    new Set([request?.group ?? "general"]),
  );
  const scroll = useRef<HTMLDivElement>(null);
  const offsets = useRef<Record<string, number>>({});
  useLayoutEffect(() => {
    if (!request || !groups.some((g) => g[0] === request.group)) return;
    setSelected(request.group);
    setVisited((v) => new Set([...v, request.group]));
    if (scroll.current) scroll.current.scrollTop = 0;
  }, [request]);
  const group = groups.find((g) => g[0] === selected)!;
  return (
    <section className="settings-page" aria-label={ui("偏好设置")}>
      <header className="settings-page-heading">
        <h1 tabIndex={-1}>{ui("偏好设置")}</h1>
        {returnAction && (
          <button className="button" onClick={returnAction}>
            {ui("返回索引任务")}
          </button>
        )}
      </header>
      <div className="settings-page-layout">
        <nav className="settings-page-nav" aria-label={ui("设置分组")}>
          {groups.map(([id, label, description, Icon]) => (
            <button
              key={id}
              aria-current={selected === id ? "page" : undefined}
              onClick={() => {
                if (scroll.current)
                  offsets.current[selected] = scroll.current.scrollTop;
                setSelected(id);
                setVisited((v) => new Set([...v, id]));
                requestAnimationFrame(() => {
                  if (scroll.current)
                    scroll.current.scrollTop = offsets.current[id] ?? 0;
                });
              }}
            >
              <Icon size={18} />
              <span>{ui(label)}</span>
            </button>
          ))}
        </nav>
        <div className="settings-page-scroll" ref={scroll}>
          <div className="settings-page-section-title">
            <h2>{ui(group[1])}</h2>
            
          </div>
          <div className="settings-content settings-page-content">
            <ExpandedSettings.Provider value={true}>
              <GroupContext.Provider value={{ selected, visited, active }}>
                {children}
              </GroupContext.Provider>
            </ExpandedSettings.Provider>
          </div>
        </div>
      </div>
    </section>
  );
}
