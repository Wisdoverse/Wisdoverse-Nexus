"""Generate promtool cases for counted room handler completions."""

import json

OPERATIONS = (
    "create_room", "delete_room", "get_room", "invite_member", "list_messages",
    "list_rooms", "send_message",
)
RATIO = "nexis_room_handler_unavailable_ratio"


def series(operation, count, error_type=None):
    if error_type is None:
        metric = f'nexis_operation_throughput_total{{operation="{operation}"}}'
    else:
        metric = (
            f'nexis_operation_errors_total{{operation="{operation}",'
            f'error_type="{error_type}"}}'
        )
    return {"series": metric, "values": f"0+{count}x5"}


def case(name, inputs, successes=0, failures=0):
    completions = successes + failures
    # Counter rates introduce floating-point rounding in Prometheus 2.48.
    expr = f"abs({RATIO} - {failures / completions}) < bool 1e-12" if completions else RATIO
    return {
        "name": name,
        "interval": "1m",
        "input_series": inputs,
        "promql_expr_test": [{
            "expr": expr,
            "eval_time": "5m",
            "exp_samples": [{"labels": "{}", "value": 1}] if completions else [],
        }],
    }


tests = [case("no counters", [])]
for index, operation in enumerate(OPERATIONS):
    failed_operation = OPERATIONS[(index + 1) % len(OPERATIONS)]
    noise = [
        series(operation, 40, "validation"),
        series(failed_operation, 37, "forbidden"),
        series("http_request", 31, "5xx"),
        series("ai_request", 29, "unavailable"),
        series("ai_request", 23),
    ]
    tests.append(case(f"{operation}: only ignored traffic", noise))
    for successes, failures in ((0, 0), (5, 0), (0, 3), (2, 1), (18, 1), (19, 1), (20, 1)):
        inputs = noise.copy()
        if successes or not failures:
            inputs.append(series(operation, successes))
        if failures or not successes:
            inputs.append(series(failed_operation, failures, "unavailable"))
        tests.append(case(
            f"{operation}: {successes} successes, {failures} failures",
            inputs,
            successes,
            failures,
        ))

    tests.append(case(
        f"{operation}: aggregate both operations",
        noise + [
            series(operation, 5), series(failed_operation, 2),
            series(operation, 1, "unavailable"), series(failed_operation, 4, "unavailable"),
        ],
        successes=7,
        failures=5,
    ))

# Promtool accepts JSON as YAML. Keep the tests next to the production rule.
print(json.dumps({
    "rule_files": ["prometheus-alert-rules.yaml"],
    "evaluation_interval": "30s",
    "tests": tests,
}))
