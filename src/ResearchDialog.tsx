import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, date, message } from "./api";
import { Modal } from "./components";
import { t as ui, tf } from "./i18n";
import { projectApi, type Project, type ProjectMemberDetail } from "./projects";
import "./research.css";

type Excerpt = { citationId: string; quote: string; fileId?: string };
type Task = { kind: "compare"; fileIds: string[] } | { kind: "counterEvidence" };
type Mode = "question" | Task["kind"];
type Search = { projectId: string; question: string; keywords?: string; task?: Task };
type Model = { endpoint: string; model: string };
type Preview = {
  search: Search;
  model: Model;
  cases: CaseOption[];
  result: { status: string; inputHash?: string; excerpts: Excerpt[]; modelInput: { question: string } | null };
};
type Confirmation = { conclusion: string; confirmedAt: number };
type Claim = { text: string; citationIds: string[]; stance?: "support" | "counter" };
type ComparisonRow = { caseId: string; cells: { dimension: string; value: Claim | null }[] };
type CaseOption = Pick<ProjectMemberDetail, "fileId" | "name">;
type Run = {
  id?: string;
  draftId?: string;
  version?: number;
  status: string;
  model?: string;
  search?: Search;
  generatedAt?: number;
  sourceStatus?: "current" | "historical" | "unverifiable";
  evidence?: Excerpt[];
  claims: Claim[];
  comparison?: ComparisonRow[];
  caseLabels?: string[];
  citations: Excerpt[];
  unknowns: string[];
  confirmation?: Confirmation | null;
};
type History = {
  runs: { id: string; question: string; generatedAt: number; confirmed: boolean }[];
  total: number;
};
const PAGE = 50;

export function ResearchDialog({ project, onClose }: { project: Project; onClose: () => void }) {
  const [question, setQuestion] = useState("");
  const [keywords, setKeywords] = useState("");
  const [mode, setMode] = useState<Mode>("question");
  const [selectedCases, setSelectedCases] = useState<CaseOption[]>([]);
  const [caseOffset, setCaseOffset] = useState(0);
  const [casePage, setCasePage] = useState<{ members: ProjectMemberDetail[]; total: number }>();
  const [caseError, setCaseError] = useState("");
  const [preview, setPreview] = useState<Preview>();
  const [run, setRun] = useState<Run>();
  const [conclusion, setConclusion] = useState("");
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [history, setHistory] = useState<History>();
  const [historyError, setHistoryError] = useState("");
  const [offset, setOffset] = useState(0);
  const [historyRefresh, setHistoryRefresh] = useState(0);
  const lock = useRef(false);
  const notice = useRef<HTMLParagraphElement>(null);
  const keywordInput = useRef<HTMLInputElement>(null);
  const busyNotice = useRef<HTMLDivElement>(null);
  const previewHeading = useRef<HTMLHeadingElement>(null);
  const resultHeading = useRef<HTMLHeadingElement>(null);
  const pendingDraft = !!run?.draftId;
  const editing = conclusion.trim().length > 0;
  const canNavigate = !busy && !pendingDraft && !editing;
  const textLength = Array.from(question.trim()).length;
  const valid = textLength > 0 && textLength <= 256 && Array.from(keywords.trim()).length <= 256
    && (mode !== "compare" || selectedCases.length >= 2);
  const conclusionFits = new TextEncoder().encode(conclusion.trim()).length <= 16384;

  useEffect(() => {
    if (busy) busyNotice.current?.focus();
    else if (error) notice.current?.focus();
    else if (preview) previewHeading.current?.focus();
    else if (run) resultHeading.current?.focus();
  }, [busy, error, preview, run]);

  useEffect(() => {
    let current = true;
    setHistory(undefined);
    setHistoryError("");
    void api<History>("research.runs.list", { projectId: project.id, offset }).then(
      (result) => { if (current) setHistory(result); },
      (reason: unknown) => { if (current) setHistoryError(message(reason)); },
    );
    return () => { current = false; };
  }, [project.id, offset, historyRefresh]);

  useEffect(() => {
    if (mode !== "compare") return;
    let current = true;
    setCasePage(undefined);
    setCaseError("");
    void projectApi.get({ id: project.id, offset: caseOffset, limit: PAGE }).then(
      (result) => { if (current) setCasePage(result); },
      (reason: unknown) => { if (current) setCaseError(message(reason)); },
    );
    return () => { current = false; };
  }, [project.id, mode, caseOffset]);

  function toggleCase(item: CaseOption) {
    setPreview(undefined);
    setSelectedCases((cases) => cases.some((entry) => entry.fileId === item.fileId)
      ? cases.filter((entry) => entry.fileId !== item.fileId)
      : cases.length < 4 ? [...cases, item] : cases);
  }

  async function perform(label: string, operation: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(label);
    setError("");
    try {
      await operation();
    } catch (reason) {
      const detail = message(reason);
      setError(mode === "compare" && String(reason).startsWith("RESEARCH_RESPONSE_INVALID:")
        ? detail + " " + ui("可将比较重点缩小到原文明确说明的一个维度，再预览证据并确认发送。")
        : detail);
    } finally {
      lock.current = false;
      setBusy("");
    }
  }

  function prepare() {
    if (!canNavigate || !valid) return;
    void perform(ui("正在查找证据…"), async () => {
      const task: Task | undefined = mode === "compare"
        ? { kind: mode, fileIds: selectedCases.map((item) => item.fileId) }
        : mode === "counterEvidence" ? { kind: mode } : undefined;
      const search = { projectId: project.id, question: question.trim(), keywords: keywords.trim() || undefined, task };
      const [result, settings] = await Promise.all([
        api<Preview["result"]>("research.search", search),
        api<{ config: Model }>("ai.settings"),
      ]);
      setRun(undefined);
      setPreview({ search, result, model: settings.config, cases: mode === "compare" ? selectedCases : [] });
    });
  }

  function send(approved: Preview) {
    const { result, model, search } = approved;
    if (!result.inputHash || !model.model || !model.endpoint) return;
    void perform(ui("正在等待模型并核对引文…"), async () => {
      setPreview(undefined);
      setRun(await api<Run>("research.run", {
        search, confirmSend: true, expectedInputHash: result.inputHash,
        expectedEndpoint: model.endpoint, expectedModel: model.model,
      }));
    });
  }

  const status = run?.sourceStatus === "historical" ? ui("历史来源，显示运行时的摘录")
    : run?.sourceStatus === "unverifiable" ? ui("暂时无法核验来源") : ui("来源核验通过");

  return createPortal(
    <Modal title={ui("项目问答")} wide onClose={onClose} dismissDisabled={!canNavigate}>
      <div className="modal-content research-content">
        <p className="research-muted">{tf("项目 · {0}", project.name)}</p>
        <div role="status" ref={busyNotice} tabIndex={-1}>{busy}</div>
        {error && <p role="alert" ref={notice} tabIndex={-1} className="research-error">{error}</p>}
        <div className="research-layout" aria-busy={!!busy}>
          <nav aria-label={ui("研究历史")} className="research-history">
            <h3>{ui("研究历史")}</h3>
            {historyError ? <p role="alert">{historyError}</p>
              : !history ? <p role="status">{ui("正在读取研究历史…")}</p>
              : history.runs.length === 0 ? <></>
              : history.runs.map((item) => (
                <button className="button research-history-item" key={item.id} disabled={!canNavigate}
                  aria-current={run?.id === item.id || undefined}
                  onClick={() => void perform(ui("正在读取研究记录…"), async () => {
                    const saved = await api<Run>("research.runs.get", { id: item.id });
                    setPreview(undefined);
                    setRun(saved);
                  })}>
                  <strong>{item.question}</strong>
                  <span>{date(item.generatedAt)} · {item.confirmed ? ui("已人工确认") : ui("待人工确认")}</span>
                </button>
              ))}
            <div className="research-actions">
              {offset > 0 && <button className="button" disabled={!canNavigate} onClick={() => setOffset(offset - PAGE)}>{ui("上一页")}</button>}
              {history && offset + PAGE < history.total && <button className="button" disabled={!canNavigate} onClick={() => setOffset(offset + PAGE)}>{ui("下一页")}</button>}
            </div>
          </nav>
          <div className="research-main">
            <form className="research-section" onSubmit={(event) => { event.preventDefault(); prepare(); }}>
              <label>{ui("研究任务")}
                <select value={mode} disabled={!canNavigate} onChange={(event) => {
                  setMode(event.target.value as Mode);
                  setPreview(undefined);
                }}>
                  <option value="question">{ui("项目问答")}</option>
                  <option value="compare">{ui("比较案例")}</option>
                  <option value="counterEvidence">{ui("寻找反证")}</option>
                </select>
              </label>
              {mode === "compare" && <fieldset className="research-cases" disabled={!canNavigate}>
                <legend>{ui("选择 2 至 4 个案例")}</legend>
                {selectedCases.length > 0 && <ul>{selectedCases.map((item, index) => (
                  <li key={item.fileId}>C{index + 1} · {item.name}{" "}
                    <button type="button" className="button" onClick={() => toggleCase(item)}>{ui("移除案例")}</button>
                  </li>
                ))}</ul>}
                {caseError ? <p role="alert">{caseError}</p> : !casePage ? <p role="status">{ui("正在读取案例…")}</p> : <>
                  {casePage.members.filter((item) => !item.removed && item.fileStatus === "available").map((item) => {
                    const checked = selectedCases.some((entry) => entry.fileId === item.fileId);
                    return <label className="research-case-option" key={item.fileId}>
                      <input type="checkbox" checked={checked} disabled={!checked && selectedCases.length >= 4}
                        onChange={() => toggleCase({fileId:item.fileId,name:item.name})} />
                      {item.name}
                    </label>;
                  })}
                  <div className="research-actions">
                    {caseOffset > 0 && <button type="button" className="button" onClick={() => setCaseOffset(caseOffset - PAGE)}>{ui("上一页")}</button>}
                    {caseOffset + PAGE < casePage.total && <button type="button" className="button" onClick={() => setCaseOffset(caseOffset + PAGE)}>{ui("下一页")}</button>}
                  </div>
                </>}
              </fieldset>}
              <label>{mode === "counterEvidence" ? ui("要检验的判断") : mode === "compare" ? ui("比较重点") : ui("研究问题")}
                <textarea rows={2} maxLength={512} required value={question} disabled={!canNavigate}
                  onChange={(event) => { setQuestion(event.target.value); setPreview(undefined); }} />
              </label>
              <label>{ui("检索词（选填，用空格分隔）")}
                <input className="search-focus" ref={keywordInput} aria-describedby="research-keyword-help" maxLength={512} value={keywords} disabled={!canNavigate}
                  onChange={(event) => { setKeywords(event.target.value); setPreview(undefined); }} />
              </label>
              <p id="research-keyword-help" className="research-muted">{ui("留空时用问题查找摘录。完整问句可能无法匹配，可填写原文中的短词，例如“荷载”或“屋顶”，多个词用空格分隔。")}</p>
              <></>
              <div className="research-actions">
                <button className="button primary" disabled={!canNavigate || !valid}>{ui("预览证据")}</button>
              </div>
            </form>
            {preview && (
              <section className="research-section">
                <h3 ref={previewHeading} tabIndex={-1}>{ui("发送预览")}</h3>
                {preview.result.modelInput ? <>
                  <p>{preview.result.modelInput.question}</p>
                  {preview.cases.length > 0 && <ol>{preview.cases.map((item, index) => (
                    <li key={item.fileId}>C{index + 1} · {item.name}</li>
                  ))}</ol>}
                  <ExcerptList items={preview.result.excerpts} cases={preview.cases} />
                  {preview.model.endpoint && preview.model.model ? <>
                    <></>
                    <dl className="research-destination">
                      <dt>{ui("发送模型")}</dt><dd>{preview.model.model}</dd>
                      <dt>{ui("服务地址")}</dt><dd>{preview.model.endpoint}</dd>
                    </dl>
                    <div className="research-actions">
                      <button className="button primary" disabled={!!busy} onClick={() => send(preview)}>{ui("确认发送")}</button>
                    </div>
                  </> : <p role="status">{ui("请在偏好设置中配置模型和服务地址。")}</p>}
                </> : <>
                  <p role="status">{ui("本次未找到可发送的摘录，尚未调用模型。这不表示资料中没有答案。")}</p>
                  <p className="research-muted">{tf("本次检索内容：{0}", preview.search.keywords || preview.search.question)}</p>
                  <></>
                  <button className="button" type="button" disabled={!canNavigate} onClick={() => keywordInput.current?.focus()}>{ui("修改检索词")}</button>
                </>}
              </section>
            )}
            {run && (
              <section className="research-section">
                <h3 ref={resultHeading} tabIndex={-1}>{ui("模型原答")}</h3>
                {run.search && <p><strong>{run.search.question}</strong></p>}
                {run.model && <p className="research-muted">{run.model}{run.generatedAt ? ` · ${date(run.generatedAt)}` : ""}</p>}
                {run.id && <p className="research-muted">{status}</p>}
                {run.comparison ? <Comparison rows={run.comparison} labels={run.caseLabels ?? []} />
                  : run.search?.task?.kind === "counterEvidence" ? <>
                    <h4>{ui("支持判断的证据")}</h4>
                    <ClaimsList items={run.claims.filter((item) => item.stance === "support")} empty={ui("本次未找到支持证据。")} />
                    <h4>{ui("反对或限制判断的证据")}</h4>
                    <ClaimsList items={run.claims.filter((item) => item.stance === "counter")} empty={ui("本次未找到反对或限制证据。")} />
                  </> : <ClaimsList items={run.claims} empty={ui("证据不足，未形成结论。")} />}
                {run.citations.length > 0 && <><h4>{ui("核验过的引文")}</h4><ExcerptList items={run.citations} /></>}
                {run.unknowns.length > 0 && <><h4>{ui("待解问题")}</h4><ul>{run.unknowns.map((item, index) => <li key={index}>{item}</li>)}</ul></>}
                {run.evidence && run.evidence.length > 0 && (
                  <details><summary>{ui("查看本次全部证据")}</summary><ExcerptList items={run.evidence} /></details>
                )}
                {run.draftId && <div className="research-actions">
                  <button className="button primary" disabled={!!busy} onClick={() => void perform(ui("正在保存研究记录…"), async () => {
                    setRun(await api<Run>("research.runs.save", { draftId: run.draftId }));
                    setOffset(0);
                    setHistoryRefresh((value) => value + 1);
                  })}>{ui("保存研究记录")}</button>
                  <button className="button" disabled={!!busy} onClick={() => setRun(undefined)}>{ui("放弃未保存的结果")}</button>
                </div>}
                {run.id && <section className="research-section">
                  <h4>{ui("人工确认结论")}</h4>
                  {run.confirmation ? <p className="research-quote">{run.confirmation.conclusion}</p>
                    : run.sourceStatus !== "current" ? <></>
                    : <form className="research-section" onSubmit={(event) => {
                      event.preventDefault();
                      if (!editing || !conclusionFits) return;
                      void perform(ui("正在确认结论…"), async () => {
                        const result = await api<{ version: number; confirmation: Confirmation }>("research.runs.confirm", {
                          id: run.id, expectedVersion: run.version, conclusion,
                        });
                        setRun({ ...run, ...result });
                        setConclusion("");
                        setHistoryRefresh((value) => value + 1);
                      });
                    }}>
                      <label>{ui("填写你认可的结论")}
                        <textarea rows={3} maxLength={16384} value={conclusion} disabled={!!busy}
                          onChange={(event) => setConclusion(event.target.value)} />
                      </label>
                      <div className="research-actions">
                        <button className="button primary" disabled={!!busy || !editing || !conclusionFits}>{ui("保存人工确认")}</button>
                        {editing && <button type="button" className="button" disabled={!!busy} onClick={() => setConclusion("")}>{ui("清除未保存的结论")}</button>}
                      </div>
                    </form>}
                </section>}
              </section>
            )}
          </div>
        </div>
      </div>
    </Modal>,
    document.body,
  );
}

function ExcerptList({ items, cases = [] }: { items: Excerpt[]; cases?: CaseOption[] }) {
  return <ol className="research-excerpts">{items.map((item) => {
    const index = cases.findIndex((entry) => entry.fileId === item.fileId);
    return <li key={item.citationId}><strong>{item.citationId}{index >= 0 ? ` · C${index + 1}` : ""}</strong>
      <blockquote className="research-quote">{item.quote}</blockquote></li>;
  })}</ol>;
}

function ClaimsList({ items, empty }: { items: Claim[]; empty: string }) {
  return items.length ? <ul>{items.map((claim, index) => (
    <li key={index}>{claim.text} <strong>{claim.citationIds.join(" · ")}</strong></li>
  ))}</ul> : <p>{empty}</p>;
}

function Comparison({ rows, labels }: { rows: ComparisonRow[]; labels: string[] }) {
  const dimensions = [
    ["space", ui("空间组织")], ["shelter", ui("遮蔽")],
    ["materials", ui("材料")], ["conditions", ui("适用条件")],
  ];
  return <div className="research-comparison" tabIndex={0} role="region" aria-label={ui("案例比较结果")}>
    <table aria-label={ui("案例比较结果")}>
      <thead><tr><th scope="col">{ui("比较维度")}</th>{rows.map((row, index) => (
        <th key={row.caseId} scope="col">{row.caseId} · {labels[index]}</th>
      ))}</tr></thead>
      <tbody>{dimensions.map(([dimension, label]) => <tr key={dimension}>
        <th scope="row">{label}</th>{rows.map((row) => {
          const cell = row.cells.find((item) => item.dimension === dimension)?.value;
          return <td key={row.caseId}>{cell ? <>{cell.text} <strong>{cell.citationIds.join(" · ")}</strong></>
            : <span className="research-muted">{ui("未提供")}</span>}</td>;
        })}
      </tr>)}</tbody>
    </table>
  </div>;
}
