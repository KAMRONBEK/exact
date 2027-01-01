mod common;
#[path = "common/policies.rs"]
mod policies;
#[path = "common/uncached.rs"]
mod uncached;

mod anchor;
mod block_and_ifc;
mod cold_and_general;
mod column_edits;
mod column_fresh;
mod column_lines;
mod column_work;
mod deferred_minimum;
mod edited_and_fresh;
mod end_to_end_reuse_and_receipts;
#[path = "features/main.rs"]
mod features;
mod flow_and_position;
mod fragmentation;
mod grid_contributions;
mod grid_fit_content;
mod height_readers;
mod inline_edits;
mod inline_repairs;
mod measured_leaves;
mod placed_reads;
mod plain_text;
mod prepared_cache;
mod ratio_sizing;
mod scroll_containers;
mod scrolled_texts;
mod settle;
mod static_position_law;
mod tree_stores;
mod wave8;
mod work_bounds;
mod wrapped_flex;
