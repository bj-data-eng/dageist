"""Execute only the Rust test's generated expressions on bounded, authored rows."""

import ast
import json
import runpy
import struct
import sys
from importlib.metadata import version
from pathlib import Path


def load_verified_polars():
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_absolute():
        raise ValueError("expected the trusted checkout's wheel verification script")
    setup = runpy.run_path(sys.argv[1])
    setup["require_supported_host"]()
    return setup["check_environment"](Path(sys.prefix))


pl = load_verified_polars()

LIMIT = 64 * 1024
MAX_CASES = 33
MAX_ROWS = 4
DTYPES = {
    "String": pl.String,
    "Int64": pl.Int64,
    "Boolean": pl.Boolean,
    "Float64": pl.Float64,
}
CALLS = {
    ("polars", "col"): ("polars.col", "expression"),
    ("polars", "lit"): ("polars.lit", "expression"),
    ("polars", "when"): ("polars.when", "when"),
    ("when", "then"): ("When.then", "then"),
    ("then", "otherwise"): ("Then.otherwise", "expression"),
    ("frame", "group_by"): ("LazyFrame.group_by", "grouped"),
    ("grouped", "agg"): ("LazyGroupBy.agg", "frame"),
    **{("frame", name): ("LazyFrame." + name, "frame") for name in (
        "drop_nulls", "filter", "head", "reverse", "select", "slice", "tail",
    )},
    **{("expression", name): ("Expr." + name, "expression") for name in (
        "add", "cast", "eq", "eq_missing", "first", "is_not_null", "is_null",
        "last", "max", "min", "mul", "neg", "not_", "shift", "sqrt", "sub", "sum", "xor",
    )},
    **{("string expression", name): ("Expr.str." + name, "expression") for name in (
        "ends_with", "starts_with", "to_uppercase",
    )},
}
ATTRIBUTES = {name for _, name in CALLS} | set(DTYPES) | {"str"}
KEYWORDS = {
    "dtype", "length", "maintain_order", "n", "offset", "other", "predicates",
    "prefix", "strict", "suffix", "total",
}
NODES = (
    ast.Expression,
    ast.Call,
    ast.Attribute,
    ast.Name,
    ast.Load,
    ast.Constant,
    ast.UnaryOp,
    ast.UAdd,
    ast.USub,
    ast.keyword,
    ast.Starred,
    ast.List,
    ast.Tuple,
)


def load_source(source):
    fields = source["schema"]
    rows = source["rows"]
    if len(rows) > MAX_ROWS:
        raise ValueError("too many source rows")
    schema = [(name, DTYPES[dtype]) for name, dtype in fields]
    rows = [
        [decode_scalar(dtype, cell) for (_, dtype), cell in zip(fields, row, strict=True)]
        for row in rows
    ]
    return pl.DataFrame(rows, schema=schema, orient="row", strict=True).lazy()


def decode_scalar(dtype, cell):
    if cell is None:
        return None
    if dtype == "String":
        return cell["string"]
    if dtype == "Int64":
        return int(cell["i64"])
    if dtype == "Boolean":
        return cell["bool"]
    if dtype == "Float64":
        return struct.unpack(">d", bytes.fromhex(cell["f64"]))[0]
    raise ValueError(f"unsupported fixture dtype {dtype}")


def encode_scalar(dtype, cell):
    if cell is None:
        return None
    if dtype == pl.String:
        return {"string": cell}
    if dtype == pl.Int64:
        return {"i64": str(cell)}
    if dtype == pl.Boolean:
        return {"bool": cell}
    if dtype == pl.Float64:
        return {"f64": struct.pack(">d", cell).hex()}
    raise ValueError(f"unsupported result dtype {dtype!r}")


def fields(schema):
    return [
        [name, next((key for key, dtype in DTYPES.items() if dtype == value), str(value))]
        for name, value in schema.items()
    ]


def receiver_kind(node):
    if isinstance(node, ast.Name):
        return {"lf": "frame", "pl": "polars"}.get(node.id)
    if isinstance(node, ast.Call):
        return classify_call(node)[1]
    if isinstance(node, ast.Attribute) and node.attr == "str":
        if receiver_kind(node.value) == "expression":
            return "string expression"
    raise ValueError("unsupported call receiver")


def classify_call(node):
    if not isinstance(node.func, ast.Attribute):
        raise ValueError("unsupported callable")
    owner = receiver_kind(node.func.value)
    try:
        return CALLS[(owner, node.func.attr)]
    except KeyError as error:
        raise ValueError("unsupported callable at this receiver") from error


def compile_fixture(text):
    root = ast.parse(text, mode="eval")
    nodes = list(ast.walk(root))
    if len(nodes) > 128:
        raise ValueError("too many fixture syntax nodes")
    calls = set()
    for node in nodes:
        if not isinstance(node, NODES):
            raise ValueError(f"unsupported fixture syntax {node.__class__.__name__}")
        if isinstance(node, ast.Name) and node.id not in {"lf", "pl"}:
            raise ValueError(f"unsupported fixture name {node.id}")
        if isinstance(node, ast.Attribute):
            if node.attr not in ATTRIBUTES:
                raise ValueError(f"unsupported fixture attribute {node.attr}")
            if node.attr in DTYPES and not (
                isinstance(node.value, ast.Name) and node.value.id == "pl"
            ):
                raise ValueError("unsupported dtype receiver")
        if isinstance(node, ast.Call):
            entry, _ = classify_call(node)
            calls.add(entry)
        if isinstance(node, ast.Constant) and type(node.value) not in (str, int, float, bool, type(None)):
            raise ValueError("unsupported fixture constant")
        if isinstance(node, ast.keyword) and node.arg not in KEYWORDS:
            raise ValueError("unsupported fixture keyword")
    if not isinstance(root.body, ast.Call) or classify_call(root.body)[1] != "frame":
        raise ValueError("fixture must end in an authored frame call")
    return compile(root, "<generated fixture>", "eval"), sorted(calls)


def observed_rows(schema, table):
    rows_schema = fields(table.schema)
    result = {"schema": schema, "rows_schema": rows_schema}
    if rows_schema != schema:
        return dict(result, kind="incomparable", reason="runtime-schema")
    if any(dtype not in DTYPES.values() for dtype in table.dtypes):
        return dict(result, kind="incomparable", reason="unsupported-rows")
    rows = [
        [encode_scalar(dtype, cell) for dtype, cell in zip(table.dtypes, row, strict=True)]
        for row in table.rows()
    ]
    return dict(result, kind="rows", rows=rows)


def refusal(phase, schema, error):
    return {
        "kind": "refused",
        "phase": phase,
        "schema": schema,
        "diagnostic": f"{type(error).__name__}: {str(error).splitlines()[0]}",
    }


def observe(source, compiled):
    try:
        plan = eval(compiled, {"__builtins__": {}, "lf": source, "pl": pl})
    except (pl.exceptions.PolarsError, ValueError) as error:
        return refusal("construct", None, error)
    if not isinstance(plan, pl.LazyFrame):
        raise ValueError("document did not produce a LazyFrame")
    phase = "schema"
    schema = None
    try:
        schema = fields(plan.collect_schema())
        phase = "rows"
        table = plan.limit(MAX_ROWS).collect()
        return observed_rows(schema, table)
    except pl.exceptions.PolarsError as error:
        return refusal(phase, schema, error)


def query(source, case):
    compiled, calls = compile_fixture(case["document"])
    return {"id": case["id"], "calls": calls, "result": observe(source, compiled)}


def main():
    payload = sys.stdin.buffer.read(LIMIT + 1)
    if len(payload) > LIMIT:
        raise ValueError("fixture payload exceeds the trusted batch limit")
    batch = json.loads(payload)
    expected = batch["release"]
    if (pl.__version__, version("polars"), version("polars-runtime-32")) != (expected,) * 3:
        raise ValueError("the installed Python Polars releases do not match the fixture")
    cases = batch["cases"]
    if not 0 < len(cases) <= MAX_CASES or len({case["id"] for case in cases}) != len(cases):
        raise ValueError("invalid fixture case identities or count")
    result = json.dumps(
        [query(load_source(case["source"]), case) for case in cases], ensure_ascii=True,
    ).encode()
    if len(result) > LIMIT:
        raise ValueError("result payload exceeds the trusted batch limit")
    sys.stdout.buffer.write(result)


if __name__ == "__main__":
    main()
