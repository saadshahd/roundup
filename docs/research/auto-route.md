# Automatic Engine, Model, and Effort Routing (`auto-route`)

Research date: 2026-12-15.
Context: Today's incident showed the cost of manual routing across Claude Max (93–96% weekly, CI moved to `CLAUDE_API=6`), `agy` (weekly pool 95%), and OpenCode (Google AI Ultra monthly third-party allowance ran out mid-job, killing all Gemini 4 Neon jobs at once). Note: the bug where OpenCode ignores a spawn `model` is already tracked separately ("OpenCode Ignores Spawn Model") and is out of scope here.

---

## 1. Existing `roundup` Architecture and Principle Boundaries

### 1.1 Current Model & Engine Resolution
- **`crates/agents/src/models.rs`**:
  - `Adapter` enum (`ClaudeCode`, `OpenCode`, `Codex`, `Agy`) dispatches launch, observation folding, and prompt delivery.
  - `list() -> ModelList` returns `EngineOffer` entries in priority order (`claude-code`, `opencode`, `codex`, `agy`).
  - `resolve(project, role, engine, model, effort)` picks the first set of: call's own, `project.roles` entry (only if `entry.engine == engine`), else `None`.
  - `with_defaults(pair, role, child, scout)` (`CC2`, `scenarios/cost-cut.md`) fills `Builder` (`sonnet`, `medium`) and `Housekeeping` (`haiku`, `low`) only when `child && !scout && pair.engine == current()`.
- **Vendor Adapters**:
  - `crates/agents/src/claude_code/models.rs`: static `MODELS` (`fable`, `opus`, `sonnet`, `haiku`) and `EFFORTS` (`low`, `medium`, `high`, `xhigh`, `max`).
  - `crates/agents/src/agy/models.rs`: background `agy models` discovery (`model_listing.rs`, 2 s bound) + tier mapping (`sonnet -> gemini-4-hydrogen`, `opus -> gemini-4-neon`, `haiku -> gemini-3.8-flash`) with effort suffix (`low`, `medium`, `high`, `xhigh` for `neon` only).
  - `crates/agents/src/opencode/models.rs`: background `opencode models` discovery (`<provider>/<model>`), no efforts.
  - `crates/agents/src/codex/models.rs`: `$CODEX_HOME/config.toml` + `BUILTIN` (`gpt-5-codex`, `gpt-5`), efforts (`minimal`, `low`, `medium`, `high`).
- **Existing Retry & Escalation**:
  - `crates/agents/src/model_wiring.rs` (`raise_failed_builder`, `CC2`): moves a `current()`-engine Builder child from `sonnet` to `opus` once when PR checks or review fail.
  - `crates/agents/src/claude_code/status_label.rs` & `crates/agents/src/resume_wait.rs` (`U6248b`): maps `StopFailure` (`rate_limit`, `overloaded`, `server_error`) to `transient_cause` and retries the *same* engine after 1, 4, 16 min (jittered). When a weekly or monthly pool is exhausted, retrying the same engine fails repeatedly.
  - `loop/builder.py`: CI loop uses `CLAUDE_API`, `CODEX_RUNS`, `CLAUDE_RUNS` (`slot_count()`, `engine()`), falling back from Codex to Claude Code (or vice versa) when `not worked(events)`.

### 1.2 Principle Constraints to Respect (or Narrow Explicitly)
1. **P4 (Black-box harness)**: Vendor strings, env vars, and quota APIs/headers must stay inside `crates/agents/<vendor>/`. `crates/agents/src/models.rs` and `crates/rupd` only see a normalized `QuotaHeadroom` struct; `AgentAdapter` keeps its 3 seams.
2. **P8 (User picks each Agent's Model)**: Auto-routing must be opt-in (`engine: "auto"` or Project/role `auto` setting). Explicit `(engine, model, effort)` on a spawn or Project role always wins.
3. **P14 (No cost, price or token counts)**: P14 currently bars reading, storing, or showing rates, prices, or plan-limit percentages. Like the 2026-12-12 Session chart exception and `CC1`'s internal context-size read, auto-routing requires an explicit **P14 narrowing**: `rupd` may read quota headroom and internal cost-tier weights solely to select `(engine, model, effort)` and surface a plain-word reason (no money/price/meter UI).
4. **P17.3 (Outside state folds on its change)**: Never poll vendor endpoints on an idle timer. Update quota headroom passively from active Agent response headers / `StopFailure` / `429` events, and on-demand at spawn with a short TTL cache (e.g., 60 s).

---

## 2. Primary-Source Quota APIs, Limits, and Pricing

| Engine / Provider | Quota / Usage Read Mechanism (Primary Source) | Window & Limit Structure | Marginal Cost / Pricing (Primary Source) |
|---|---|---|---|
| **Claude Code (Max OAuth)** | `anthropic-ratelimit-unified-*` response headers (`resetsAt`, utilization fraction) and `/api/oauth/usage` (internal Claude Code `/usage` endpoint; rate-limited `429` if polled often). Local fallback: `StopFailure` `rate_limit` hook. | 5-hour rolling window + 7-day weekly window (e.g., resets Wed 16:00 GMT). | $0 marginal (included in Max subscription); high scarcity value near weekly cap. |
| **Claude Code (API Key)** | Official HTTP response headers ([Anthropic Rate Limits](https://platform.claude.com/docs)): `anthropic-ratelimit-requests-{limit,remaining,reset}`, `anthropic-ratelimit-tokens-{limit,remaining,reset}`, `anthropic-ratelimit-input-tokens-*`, `anthropic-ratelimit-output-tokens-*`, `retry-after` on `429`. | Per-minute RPM, ITPM, OTPM. | [Anthropic Pricing](https://platform.claude.com/docs): Opus 5.5 $4.00/$20.00 per 1M in/out ($0.20 cache read); Sonnet 5.5 $2.00/$10.00 ($0.10 cache read); Haiku 5.5 $0.10/$0.50 (<=100K) or $0.50/$2.50 (>100K); Fable 5.2 $8.00/$40.00. |
| **agy (Antigravity)** | `agy --help` exposes no `usage`/`quota` subcommand; `agy models` lists available models. Quota exhaustion is observed via vendor error/exit on launch or turn. | Weekly pool (distinct from Google AI Ultra third-party allowance). | $0 marginal (included in plan); `gemini-4-hydrogen` < `gemini-4-neon` < `gemini-3.8-flash` (cheapest). |
| **Google AI Ultra (3P Apps via OpenCode)** | [Google AI Ultra 3P Pilot](https://blog.google) (through 2027-01-09): no public quota-remaining endpoint; returns limit-reached error when exhausted. | Separate monthly allowance across OpenCode, Amp, Hermes, etc. (~$100 API-equivalent / ~370M–580M tokens empirically). | $0 marginal until exhausted; Gemini API fallback ([ai.google.dev](https://ai.google.dev/gemini-api/docs/pricing)): 3.8 Flash $0.75/$3.75 (intro through 2026-12-31, then $1.50/$7.50), Flash-Lite $0.10–$0.30/$0.40–$2.50, Pro $2.00/$12.00. |
| **OpenCode Go (`opencode-go`)** | [OpenCode Go](https://opencode.ai/go): dollar-metered unified pool; limit errors on window cap, optional OpenCode Console PAYG overflow. | 5-hour cap: **20%** of monthly pool; Weekly cap: **50%** of monthly pool (resets Mon 00:00 UTC); Monthly pool (~$60 API-equiv on Go $10/mo, 2x–4x on Go Plus $40/mo). | $0 marginal within Go pool (~30 models: GLM 5.3/5.4, Kimi K3/K3.1 Pro, DeepSeek V4, Qwen3.8/4 Max, Haiku 5.5). Note: roundup's 11-23 trial found only Haiku 5.5 finished a real build reliably—hence historical pass rate is required. |
| **OpenRouter** | [OpenRouter API](https://openrouter.ai/docs): `GET /api/v1/credits` (Management key -> `total_credits`, `total_usage` in USD), `GET /api/v1/key` (inference key -> `usage`, `usage_daily`, `usage_weekly`, `usage_monthly`, `limit_remaining`), `GET /api/v1/models` (per-model token prices). | Account credit balance + per-key daily/weekly/monthly caps. | Pass-through provider token rates + 5.5% credit purchase fee; `:free` models $0 with global rate limits; `openrouter/auto` adds 0% markup. |
| **Ollama (Local, e.g. `qwen4`)** | Local daemon availability check (`ollama ps` / HTTP `/api/tags`). | No token/dollar quota; bounded by local RAM/GPU/latency. | $0 marginal cost. |
| **Codex** | Launch/exit observation (`at capacity` / usage limit with 0 tool use, `loop/builder.py`). | Subscription rolling limits (`CODEX_RUNS` slot pool in CI). | $0 marginal (Plus/Pro subscription). |

---

## 3. Published Routing Work

1. **FrugalGPT** (Chen et al., Stanford 2023 / TMLR 2024, `arXiv:2305.05176`): Proved sequential **LLM cascades**—trying a cheap model first and escalating to a frontier model only when a quality/verification check fails—cut inference cost by up to 98% at equal accuracy. In `roundup`, `CC2` (`raise_failed_builder`) is already a 2-step cascade (`sonnet -> opus` on CI/review failure); `auto-route` generalizes this across engines and efforts.
2. **RouteLLM** (Ong et al., LMSYS / UC Berkeley 2024, `arXiv:2406.18665`): Trained lightweight routers (matrix factorization, BERT, similarity-weighted) on human preference data (Chatbot Arena), achieving >85% cost reduction while retaining ~95% of GPT-4 quality. Shows that task-conditioned historical win/pass rates outperform static model tiers.
3. **OpenRouter Auto (`openrouter/auto`) & Not Diamond** (`openrouter.ai/docs/features/auto-router`, `docs.notdiamond.ai`): Routes per prompt using complexity classification and benchmark priors with zero router markup, respecting provider/ZDR constraints and returning the chosen model in response metadata.
4. **Martian** (`withmartian.com`): Dynamic real-time routing optimizing the performance-to-cost frontier over live query distributions.

---

## 4. Deepened Routing Rule ("Best Outcome for the Lowest Cost")

### 4.1 Inputs
1. **`task_class` $t \in \{\text{Door}, \text{scout}, \text{job\_build}, \text{fix}, \text{review}\}$**:
   - Derived from `SpawnRole` (`door`, `subagent`, `job`, `consult`) + `scout` flag (and optional caller hint).
2. **Historical Pass Rate $\hat{p}(c \mid t)$**:
   - Computed from `roundup`'s own persisted Agent outcomes (`agents.db` / `Provenance`: clean `agent_exit` / landed work / no `StopFailure` or retry) per `(engine, model, task_class)` using Bayesian smoothing:
     $$\hat{p}(c \mid t) = \frac{\text{passes}_{c,t} + 2}{\text{runs}_{c,t} + 3}$$
   - Untried candidates start at $2/3 = 0.67$; models that repeatedly fail real builds (e.g., early `opencode-go` models in the 11-23 trial) drop below the task class's minimum pass floor `min_pass_rate(t)` and are excluded from `job_build` / `fix`.
3. **Live Quota Headroom $h(c) \in [0, 1]$ and Pacing**:
   - $h(c) = 1 - \max_w u_w(c)$ across active windows $w$ (5h, weekly, monthly, or remaining credit ratio).
   - **Reserve floor** $r(t)$: `Door` and `fix` have $r = 0.02$; `job_build` and `review` have $r = 0.10$; `scout` has $r = 0.20$. A pool below $r(t)$ is ineligible for task $t$ (preserving the last 10–20% of Claude Max / agy weekly pools for `Door` and hard `fix` escalations).
   - **Pacing pressure**: when a window has `resets_at` $T_{\text{reset}}$ and elapsed fraction $f_{\text{elapsed}} \in (0, 1]$, `burn_ratio` $= u_w / \max(f_{\text{elapsed}}, 0.05)$. High burn ratio (e.g. 95% used halfway through the week) scales effective headroom down:
     $$h_{\text{paced}}(c) = \text{clamp}\!\left(\frac{h(c)}{\max(1, \text{burn\_ratio}(c))},\; 0,\; 1\right)$$
4. **Effective Cost Weight $w_{\text{cost}}(c) > 0$**:
   - Combines marginal dollar tier (local Ollama = `0.05`, subscription pool with headroom = `0.2`–`0.6` by tier Flash/Haiku < Hydrogen/Sonnet < Neon/Opus, PAYG API / OpenRouter = `1.0`–`4.0` proportional to blended token price).

### 4.2 Selection Rule
Filter candidates $c = (\text{engine}, \text{model}, \text{effort})$ that are installed/authenticated, pass `check_listed`, satisfy $h(c) > r(t)$, and satisfy $\hat{p}(c \mid t) \ge p_{\min}(t)$. Pick:
$$c^*(t) = \arg\max_{c} \; \frac{\hat{p}(c \mid t) \cdot h_{\text{paced}}(c)^{\alpha}}{w_{\text{cost}}(c)^{\beta}}$$
(default $\alpha = 1.0, \beta = 0.5$, tunable; effort defaults by task class: `low` for `scout`, `medium` for `job_build`/`review`/`Door`, `high` for `fix` or `CC2` escalation).

If **no** subscription pool clears $r(t)$, fall back in order: (1) PAYG API / OpenRouter (`CLAUDE_API` / `openrouter/auto`), (2) local Ollama (`qwen4`), (3) surface `CONFLICT` with the earliest `resets_at`.

### 4.3 Mid-Run Quota Fallback & User Visibility
- **Quota error detection**: When an active Agent hits a quota exhaustion signal (`429`, `StopFailure` `rate_limit` with `resets_at` > retry bound, Google AI Ultra limit-reached, or Codex `at capacity`), its Adapter emits a normalized `QuotaExhausted { resets_at }` observation.
- **Automatic cross-engine fallback**: Instead of retrying the exhausted engine for 16 min (`resume_wait.rs`), `rupd` marks `(engine, model)` exhausted until `resets_at`, picks $c^*(t)$ from the remaining candidates, and starts/hands off the task on the new `(engine, model, effort)` carrying the Agent's `Pad` note (`CC1` / `PU2`) or Work order.
- **Reason shown**: Every `auto` spawn and mid-run fallback records a one-line `route_reason` on the Agent node/message (e.g., `auto: agy/gemini-4-hydrogen-medium (claude-code weekly 95% full, resets Wed 16:00Z)`), never showing raw dollar amounts or token meters (`P14`).
