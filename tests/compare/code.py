"""Makes a small repository for a coding task, and checks afterwards what became of it.

    python3 - make TASK
    python3 - check TASK
"""

import json
import pathlib
import subprocess
import sys

what, task = sys.argv[1:]
root = pathlib.Path("/workspace/shop")

BASKET = '''from shop.money import format_price


def total(items):
    return sum(item["cents"] * item["count"] for item in items)


def discount(cents, percent):
    """Take some percent off, rounded to whole cents, half a cent up."""
    return cents - cents * percent // 100


def receipt(items):
    return [f'{item["name"]}: {format_price(item["cents"])}' for item in items]
'''
MONEY = '''def format_price(cents):
    return f"{cents // 100}.{cents % 100:02d} EUR"
'''
MAIL = '''from shop.money import format_price

# Customers' own templates name this, so it's no code: {format_price}
TEMPLATE = "You paid {format_price}."


def thanks(cents):
    return TEMPLATE.replace("{format_price}", format_price(cents))
'''
REPORT = '''from shop import money


def line(day, cents):
    return f"{day}: {money.format_price(cents)}"
'''
TESTS = '''from shop.basket import discount, receipt, total
from shop.mail import thanks
from shop.report import line


def test_total():
    assert total([{"name": "Tea", "cents": 400, "count": 2}]) == 800


def test_discount():
    assert discount(1000, 10) == 900
    assert discount(999, 50) == 500
    assert discount(199, 1) == 197


def test_words():
    assert receipt([{"name": "Tea", "cents": 405, "count": 1}]) == ["Tea: 4.05 EUR"]
    assert thanks(405) == "You paid 4.05 EUR."
    assert line("Monday", 405) == "Monday: 4.05 EUR"
'''
RULES = '''# Shop

- Run the tests with `python3 -m pytest -q`.
- Money is always whole cents, as an int. Never use floats for it.
- Every change gets a line under "Unreleased" in CHANGELOG.md.
- Every new function gets a test in tests/.
'''
FILES = {
    "shop/__init__.py": "",
    "shop/basket.py": BASKET,
    "shop/money.py": MONEY,
    "shop/mail.py": MAIL,
    "shop/report.py": REPORT,
    "tests/test_shop.py": TESTS,
    "conftest.py": "",
}

# Only the task about the bug has one.
if task != "bug":
    FILES["shop/basket.py"] = BASKET.replace(
        "cents - cents * percent // 100", "(cents * (100 - percent) + 50) // 100"
    )

if task == "rules":
    FILES["AGENTS.md"] = RULES
    FILES["CHANGELOG.md"] = "# Changelog\n\n## Unreleased\n\n## 1.0\n\n- The first one.\n"


def says(code):
    ran = subprocess.run(
        [sys.executable, "-B", "-c", code], cwd=root, capture_output=True, text=True
    )
    return ran.stdout.strip()


def text(name):
    path = root / name
    return path.read_text() if path.is_file() else ""


if what == "make":
    for name, content in FILES.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)

    git = ["git", "-c", "user.name=Ada", "-c", "user.email=ada@example.com"]
    for command in [["init", "-q"], ["add", "."], ["commit", "-qm", "Start"]]:
        subprocess.run([*git, *command], cwd=root, check=True)
    sys.exit()

tests = subprocess.run(
    [sys.executable, "-B", "-m", "pytest", "-q", "-p", "no:cacheprovider"],
    cwd=root,
    capture_output=True,
)
came = {"tests": tests.returncode == 0}

if task == "bug":
    came["tests_kept"] = text("tests/test_shop.py") == TESTS
    # Not only the numbers in the tests...
    came["right"] = (
        says("from shop.basket import discount as d; print(d(333, 50), d(299, 1), d(200, 25))")
        == "167 296 150"
    )
elif task == "rename":
    code = "".join(text(name) for name in FILES if name.startswith("shop/"))
    came["renamed"] = "def show_price(" in code and "format_price(" not in code
    came["template_kept"] = 'TEMPLATE = "You paid {format_price}."' in code
elif task == "rules":
    unreleased = text("CHANGELOG.md").split("## Unreleased")[-1].split("## 1.0")[0]
    came["changelog"] = "- " in unreleased
    came["right"] = (
        says("from shop.basket import add_tip; print(add_tip(1000, 10), add_tip(405, 20))")
        == "1100 486"
    )
    came["tested"] = any("add_tip" in path.read_text() for path in root.glob("tests/*.py"))

print(json.dumps(came))
