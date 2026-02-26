#define rustg_json_is_valid(text) (RUSTG_CALL(RUST_G, "json_is_valid")(text) == "true")

// Native power shadow solver hooks (implemented in rust-g fork).
#define rustg_power_shadow_solve(payload_json) RUSTG_CALL(RUST_G, "power_shadow_solve")(payload_json)
#define rustg_power_shadow_solve_many(payload_json) RUSTG_CALL(RUST_G, "power_shadow_solve_many")(payload_json)
#define rustg_power_shadow_stateful_apply(payload_json) RUSTG_CALL(RUST_G, "power_shadow_stateful_apply")(payload_json)
/proc/rustg_power_shadow_stateful_reset()
	return RUSTG_CALL(RUST_G, "power_shadow_stateful_reset")()
