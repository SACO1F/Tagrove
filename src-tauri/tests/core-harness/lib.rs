// Compile the production modules directly, without booting a Tauri WebView.
// This complements desktop integration testing; it does not replace it.
#![allow(dead_code)]
#[cfg(test)]
#[path = "../../../scripts/search-eval/eval.rs"]
mod search_eval;
#[path = "../../src/query_plan.rs"]
mod query_plan;
#[path = "../../src/query_parser.rs"]
mod query_parser;
#[path = "../../src/query_dates.rs"]
mod query_dates;
#[path = "../../src/query_merge.rs"]
mod query_merge;
#[path = "../../src/filter_spec.rs"]
mod filter_spec;
#[path = "../../src/retrieval.rs"]
mod retrieval;
#[path = "../../src/visual_scope.rs"]
mod visual_scope;
#[path = "../../src/visual_host.rs"]
mod visual_host;
#[path = "../../src/visual_capability.rs"]
mod visual_capability;
#[path = "../../src/visual_index.rs"]
mod visual_index;
#[path = "../../src/visual_region.rs"]
mod visual_region;
#[path = "../../src/visual_region_cache.rs"]
mod visual_region_cache;
#[path = "../../src/visual_region_query.rs"]
mod visual_region_query;
#[path = "../../src/visual_tasks.rs"]
mod visual_tasks;
#[path = "../../src/visual_coverage.rs"]
mod visual_coverage;
#[path = "../../src/visual_query.rs"]
mod visual_query;
#[path = "../../src/anchors.rs"]
mod anchors;
#[path = "../../src/content_chunks.rs"]
mod content_chunks;
#[path = "../../src/embedding_store.rs"]
mod embedding_store;
#[path = "../../src/semantic_batches.rs"]
mod semantic_batches;
#[path = "../../src/projects.rs"]
mod projects;
#[path = "../../src/questions.rs"]
mod questions;
#[path = "../../src/question_matches.rs"]
mod question_matches;
#[path = "../../src/question_findings.rs"]
mod question_findings;
#[path = "../../src/question_feedback.rs"]
mod question_feedback;
#[path = "../../src/question_schedule.rs"]
mod question_schedule;
#[path = "../../src/board_export.rs"]
mod board_export;
#[path = "../../src/boards.rs"]
mod boards;
#[path = "../../src/branches.rs"]
mod branches;
#[path = "../../src/decisions.rs"]
mod decisions;
#[path = "../../src/methods.rs"]
mod methods;
#[path = "../../src/external_read.rs"]
mod external_read;
#[cfg(windows)]
#[path = "../../src/external_pipe.rs"]
mod external_pipe;
#[path = "../../src/boards_store.rs"]
mod boards_store;
#[path = "../../src/boards_history.rs"]
mod boards_history;
#[cfg(test)]
#[path = "../../src/boards_history_tests.rs"]
mod boards_history_tests;
#[cfg(test)]
#[path = "../../src/boards_store_tests.rs"]
mod boards_store_tests;
#[path = "../../src/project_import.rs"]
mod project_import;
#[path = "../../src/memory_events.rs"]
mod memory_events;
#[path = "../../src/evidence_refs.rs"]
mod evidence_refs;
#[path = "../../src/research.rs"]
mod research;
#[path = "../../src/research_runs.rs"]
mod research_runs;
#[path="../../src/preferences.rs"]
mod preferences;
#[path="../../src/preference_rank.rs"]
mod preference_rank;
#[path="../../src/preference_signals.rs"]
mod preference_signals;
#[path="../../src/preference_query.rs"]
mod preference_query;
#[path = "../../src/operation_log.rs"]
mod operation_log;
#[path = "../../src/ai.rs"]
mod ai;
#[path = "../../src/ai_review.rs"]
mod ai_review;
#[cfg(test)]
#[path = "../../src/ai_review_tests.rs"]
mod ai_review_tests;
#[path = "../../src/ai_worker.rs"]
mod ai_worker;
#[path = "../../src/annotation.rs"]
mod annotation;
#[cfg(test)]
#[path = "../../src/auto_tag_tests.rs"]
mod auto_tag_tests;
#[path = "../../src/auto_tags.rs"]
mod auto_tags;
#[path = "../../src/backup.rs"]
mod backup;
#[path = "../../src/cache.rs"]
mod cache;
#[path = "../../src/search.rs"]
mod search;
#[path = "../../src/pdf_index.rs"]
mod pdf_index;
#[path = "../../src/db.rs"]
mod db;
#[path = "../../src/notebook_state.rs"]
mod notebook_state;
#[path = "../../src/fsops.rs"]
mod fsops;
#[path = "../../src/model.rs"]
mod model;
#[path = "../../src/tag_organize.rs"]
mod tag_organize;
#[path = "../../src/tag_aliases.rs"]
mod tag_aliases;
#[path = "../../src/office.rs"]
mod office;
#[path = "../../src/support.rs"]
mod support;
#[path = "../../src/window_geometry.rs"]
mod window_geometry;
#[cfg(test)]
#[path = "../../src/beta2_tests.rs"]
mod beta2_tests;

#[path = "../../src/transfer.rs"]
mod transfer;
#[cfg(test)]
#[path = "../../src/transfer_tests.rs"]
mod transfer_tests;

#[path = "../../src/path_repair.rs"]
mod path_repair;

#[path = "../../src/watch.rs"]
mod watch;

#[path = "../../src/text_document.rs"]
mod text_document;

#[path = "../../src/semantic.rs"]
mod semantic;
#[path = "../../src/natural_filter.rs"]
mod natural_filter;

#[path = "../../src/tag_groups.rs"]
mod tag_groups;

#[path = "../../src/reader_state.rs"]
mod reader_state;

#[path = "../../src/search_quality.rs"]
mod search_quality;

#[cfg(test)]
#[path = "../../src/performance_tests.rs"]
mod performance_tests;

#[path="../../src/capture.rs"]
mod capture;
#[path="../../src/capture_options.rs"]
mod capture_options;
#[path = "../../src/web_reading.rs"]
mod web_reading;

#[path = "../../src/image_capture.rs"]
mod image_capture;

#[path = "../../src/capture_browser.rs"]
mod capture_browser;

#[path = "../../src/worker_protocol.rs"]
mod worker_protocol;
#[path = "../../src/ocr.rs"]
mod ocr;

#[cfg(test)]
#[path="../../src/visual_runner_experiment.rs"]
mod visual_runner_experiment;

#[cfg(all(test,windows))]
#[path="../../src/visual_runner_session.rs"]
mod visual_runner_session;

#[cfg(all(test,windows))]
#[path="../../src/visual_runner_control.rs"]
mod visual_runner_control;

#[path="../../src/visual_runner_contract.rs"]
mod visual_runner_contract;

#[path="../../src/visual_runner_protocol.rs"]
mod visual_runner_protocol;
#[cfg(windows)]
#[path="../../src/visual_runner_assets.rs"]
mod visual_runner_assets;

#[path="../../src/visual_query_service.rs"]
mod visual_query_service;

#[path="../../src/visual_runner_install.rs"]
mod visual_runner_install;
#[cfg(windows)]
#[path="../../src/visual_runner_runtime.rs"]
mod visual_runner_runtime;
