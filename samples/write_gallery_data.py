"""Writes the data files of the gallery workspace from those of the orders sample.

Usage: python samples/write_gallery_data.py samples/orders/data samples/gallery/data

Run with the Python Polars of the release the engine is built from. The gallery's examples all
begin from one table, the order lines with their product and their customer.
"""
import shutil
import sys
from pathlib import Path

import polars as pl

orders = Path(sys.argv[1])
data = Path(sys.argv[2])
data.mkdir(parents=True, exist_ok=True)

(
    pl.read_parquet(orders / "orders.parquet")
    .join(pl.read_parquet(orders / "products.parquet"), on="product_id", how="left")
    .join(pl.read_csv(orders / "customers.csv"), on="customer_id", how="left")
    .with_columns(line_total=pl.col("quantity") * pl.col("unit_price"))
    .sort("order_id")
    .write_parquet(data / "order_lines.parquet")
)
(
    pl.read_csv(orders / "categories.csv")
    .select("category")
    .write_csv(data / "category_names.csv", line_terminator="\n")
)
for file in ("products.parquet", "customers.csv"):
    shutil.copyfile(orders / file, data / file)
