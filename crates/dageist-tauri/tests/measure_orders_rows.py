"""Evaluate the authored Orders benchmark directly with pinned Python Polars."""

from datetime import datetime
import json
import math
from pathlib import Path
import sys

import polars as pl


def column(expression):
    start = expression["start"]
    assert start["entry"] == "polars.col" and set(start["arguments"]) == {"name"}
    name, = start["arguments"]["name"]["columns"]
    return pl.col(name)


def operand(argument):
    expression = argument["expression"]
    assert not expression["methods"]
    return column(expression)


def display(value):
    if value is None:
        return None
    if type(value) is float:
        assert math.isfinite(value) and len(str(value)) <= 9
    assert type(value) in {int, float, str, datetime}
    return str(value)


def rows(frame):
    def dtype_name(dtype):
        if isinstance(dtype, pl.Datetime):
            assert dtype.time_zone is None
            return f"Datetime({dtype.time_unit})"
        return str(dtype)

    return {"columns": [{"name": name, "dtype": dtype_name(dtype)}
                        for name, dtype in frame.schema.items()],
            "rows": [[display(cell) for cell in row] for row in frame.iter_rows()]}


def orders(fixture, spec):
    records = {path.parent.name: json.loads(path.read_text())
               for path in (fixture / "nodes").glob("*/node.json")}
    target, = [id_ for id_, node in records.items() if node["name"] == spec["node"]]
    transform = records[target]
    join, multiply, filter_ = json.loads((fixture / "nodes" / target / "steps.json").read_text())["steps"]
    join_args = join["call"]["arguments"]
    assert (join["id"], join["call"]["entry"], spec["parameter"]) == (
        spec["step"], "LazyFrame.join", "maintain_order")
    assert set(join_args) == {"other", "left_on", "right_on", "how", "maintain_order"}
    assert join_args["how"] == {"choice": "left"}
    left, = join_args["left_on"]["many"]
    right, = join_args["right_on"]["many"]

    def scan(reference):
        assert reference["kind"] == "table"
        source = records[reference["node"]]
        assert source["kind"] == "source" and source["file"]["format"] == "parquet"
        path = fixture / source["file"]["path"]
        assert path.resolve(strict=True).is_relative_to(fixture)
        return pl.read_parquet(path)

    table = transform["inputs"][join_args["other"]["table"]]
    assert table["takes"] == "table"
    source = scan(transform["start"])
    joined = source.join(scan(table["from"]), how="left", maintain_order="none",
                         left_on=operand(left), right_on=operand(right))

    assert multiply["call"]["entry"] == "LazyFrame.with_columns"
    pair, = multiply["call"]["arguments"]["named_exprs"]["pairs"]
    name, = pair[0]["columns"]
    expression = pair[1]["expression"]
    operation, = expression["methods"]
    assert operation["entry"] == "Expr.mul"
    multiplied = joined.with_columns((column(expression) * operand(operation["arguments"]["other"])).alias(name))

    assert filter_["call"]["entry"] == "LazyFrame.filter"
    predicate, = filter_["call"]["arguments"]["predicates"]["many"]
    expression = predicate["expression"]
    operation, = expression["methods"]
    assert operation["entry"] == "Expr.ge"
    parameter = operation["arguments"]["other"]["expression"]
    assert not parameter["methods"]
    connected = transform["inputs"][parameter["start"]["input"]]
    assert connected["takes"] == "value" and connected["from"]["kind"] == "parameter"
    value = records[connected["from"]["node"]]["values"][connected["from"]["name"]]
    assert value["dtype"] == "Int64"
    filtered = multiplied.filter(column(expression) >= int(value["text"]))

    return {"version": pl.__version__, "source_rows": source.height, "steps": [
        {"id": step["id"], **rows(frame)}
        for step, frame in ((join, joined), (multiply, multiplied), (filter_, filtered))
    ]}


if __name__ == "__main__":
    fixture, recipe, version = sys.argv[1:]
    assert pl.__version__ == version, "the Orders oracle needs the pinned Python Polars release"
    print(json.dumps(orders(Path(fixture), json.loads(Path(recipe).read_text())["sample"])))
