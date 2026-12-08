//! What the game does across its mechanisms (the level 6 requirements): a click to an arrival, an attack to the loot on
//! its victim, a fight saved and loaded, and startup, module replacement and queued area transitions. Each flow is a
//! requirement over the areas' own boundaries, observed through core's frame (`contract_tests/`). The tree is tests alone:
//! every rule a flow crosses is its area's, and is asked there.

mod contract_tests;
