import { noSwallowedCatchRule } from "./rules/no-swallowed-catch.ts";
import { noUnguardedAsyncReadRule } from "./rules/no-unguarded-async-read.ts";
import { auditWebAssertionsRule, noNewWebAssertionsRule } from "./web-assertions/rule.mjs";
import { boundedTestTimeoutRule } from "./web-timeout/rule.mjs";
import { noInlineDeleteConfirmationRule } from "./rules/no-inline-delete-confirmation.ts";
import { noRawAnchorBoxRule } from "./rules/no-raw-anchor-box.ts";
import { requireCanvasFollowPlaceRule } from "./rules/require-canvas-follow-place.ts";
import { requireFieldFrameRule } from "./rules/require-field-frame.ts";
import { noRawListenerRule } from "./rules/no-raw-listener.ts";
import { noRawRowReadRule } from "./rules/no-raw-row-read.ts";
import { noDocumentQueryRule } from "./rules/no-document-query.ts";
import { noTooltipBypassRule } from "./rules/no-tooltip-bypass.ts";
import { eslintCompatPlugin } from "@oxlint/plugins";

import { noArrayFilterMapRule } from "./rules/no-array-filter-map.ts";
import { noReduceAccumulatorCopyRule } from "./rules/no-reduce-accumulator-copy.ts";
import { noChainedTypeAssertionsRule } from "./rules/no-chained-type-assertions.ts";
import { noConditionalEmptyObjectSpreadRule } from "./rules/no-conditional-empty-object-spread.ts";
import { noJsonEqualityRule } from "./rules/no-json-equality.ts";
import { noNullComponentRule } from "./rules/no-null-component.ts";
import { noKnownValueWideningRule } from "./rules/no-known-value-widening.ts";
import { noModuleMockingRule } from "./rules/no-module-mocking.ts";
import { noObjectParametersRule } from "./rules/no-object-parameters.ts";
import { noReflectApplyRule } from "./rules/no-reflect-apply.ts";
import { noReflectGetRule } from "./rules/no-reflect-get.ts";
import { noPromiseChainQueueRule } from "./rules/no-promise-chain-queue.ts";
import { noDraftBypassRule } from "./rules/no-draft-bypass.ts";
import { noRepairEffectRule } from "./rules/no-repair-effect.ts";
import { noStaleCounterRule } from "./rules/no-stale-counter.ts";
import { noSignalPokeRule } from "./rules/no-signal-poke.ts";
import { noRuntimeTypeofRule } from "./rules/no-runtime-typeof.ts";
import { noForbiddenTermInSymbolNamesRule } from "./rules/no-shape-in-symbol-names.ts";
import { noUnknownParametersRule } from "./rules/no-unknown-parameters.ts";
import { noUnknownReturnsRule } from "./rules/no-unknown-returns.ts";
import { noUnknownTypeAliasesRule } from "./rules/no-unknown-type-aliases.ts";
import { noUnsafeDictionaryTypeRule } from "./rules/no-unsafe-dictionary-type.ts";
import { noWidenThenAssertRule } from "./rules/no-widen-then-assert.ts";
import { requireImportExtensionRule } from "./rules/require-import-extension.ts";
import { requireReadableSpacingRule } from "./rules/require-readable-spacing.ts";
import { requireSafetyCommentForTypeAssertionRule } from "./rules/require-safety-comment-for-type-assertion.ts";

/** Generic Oxlint rules that reject low-evidence and low-signal implementation patterns. */
const antiSlopPlugin = eslintCompatPlugin({
	meta: { name: "anti-slop" },
	rules: {
        "no-swallowed-catch": noSwallowedCatchRule,
        "no-unguarded-async-read": noUnguardedAsyncReadRule,
        "bounded-test-timeout": boundedTestTimeoutRule,
        "audit-web-assertions": auditWebAssertionsRule,
        "no-new-web-assertions": noNewWebAssertionsRule,
        "no-tooltip-bypass": noTooltipBypassRule,
        "no-raw-listener": noRawListenerRule,
        "no-raw-row-read": noRawRowReadRule,
        "no-document-query": noDocumentQueryRule,
        "require-field-frame": requireFieldFrameRule,
        "no-raw-anchor-box": noRawAnchorBoxRule,
        "require-canvas-follow-place": requireCanvasFollowPlaceRule,
        "no-inline-delete-confirmation": noInlineDeleteConfirmationRule,
		"no-array-filter-map": noArrayFilterMapRule,
		"no-reduce-accumulator-copy": noReduceAccumulatorCopyRule,
		"no-chained-type-assertions": noChainedTypeAssertionsRule,
		"no-conditional-empty-object-spread": noConditionalEmptyObjectSpreadRule,
		"no-json-equality": noJsonEqualityRule,
		"no-null-component": noNullComponentRule,
		"no-known-value-widening": noKnownValueWideningRule,
		"no-module-mocking": noModuleMockingRule,
		"no-object-parameters": noObjectParametersRule,
		"no-signal-poke": noSignalPokeRule,
		"no-stale-counter": noStaleCounterRule,
		"no-repair-effect": noRepairEffectRule,
		"no-draft-bypass": noDraftBypassRule,
		"no-promise-chain-queue": noPromiseChainQueueRule,
		"no-reflect-apply": noReflectApplyRule,
		"no-reflect-get": noReflectGetRule,
		"no-runtime-typeof": noRuntimeTypeofRule,
		"no-unsafe-dictionary-type": noUnsafeDictionaryTypeRule,
		"no-shape-in-symbol-names": noForbiddenTermInSymbolNamesRule,
		"no-unknown-parameters": noUnknownParametersRule,
		"no-unknown-returns": noUnknownReturnsRule,
		"no-unknown-type-aliases": noUnknownTypeAliasesRule,
		"no-widen-then-assert": noWidenThenAssertRule,
		"require-import-extension": requireImportExtensionRule,
		"require-readable-spacing": requireReadableSpacingRule,
		"require-safety-comment-for-type-assertion": requireSafetyCommentForTypeAssertionRule,
	},
});

export default antiSlopPlugin;
