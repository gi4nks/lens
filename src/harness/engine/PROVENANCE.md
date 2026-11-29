# Embedded goal engine

Recovered from Harriet commit `c52d9ef` (MIT), the last saved embedded-engine snapshot before the guardrail split removed it. Source: sibling repository `../harriet`. Only engine modules are retained; guardrail policy loading continues through the current `harriet` package in `../policy.ts`.

This source is bundled with Lens so changing Harriet public exports cannot remove the goal engine at startup.
