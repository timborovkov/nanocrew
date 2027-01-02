# The trial for issue #286

Only for this branch. None of it goes into main.

- `src/ai/tools/layouts.rs` has the tool with both formats, and `models_lay_out_answers` in `tests/evals.rs` runs it.
- `results.jsonl` has every run: what the model sent, what was wrong with it, and what it took.
- `index.html`, with `vite.config.ts`, draws four of the results with the parts that pages have. The pictures of the cafés
  are drawings made for this.
