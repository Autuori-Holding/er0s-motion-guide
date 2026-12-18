#!/usr/bin/env python3
"""Search Openverse for openly licensed reference images/audio.

This script is the only place that performs HTTP calls; the EROS core engine
stays offline and only holds the provenance contract. Results are reference
records (inspiration-only) with licence, author, source and commercial-use
decision; media files are never downloaded.

Examples:
  scripts/openverse.py --query "cafe roma" --media image --out board.json
  scripts/openverse.py --from-json fixtures/openverse-sample.json --media image
"""

import argparse
import json
import sys
import urllib.error
import urllib.parse
import urllib.request

API_ROOT = "https://api.openverse.org/v1"
USER_AGENT = "er0s-motion-guide/0.5 (+local reference board; provenance retained)"
COMMERCIAL_LICENSES = ["cc0", "pdm", "by", "by-sa"]
LICENSES = {"cc0", "pdm", "by", "by-sa", "by-nc", "by-nc-sa", "by-nc-nd", "by-nd"}
MAX_RESPONSE_BYTES = 4 * 1024 * 1024


def normalize_license(value: str) -> str:
    value = (value or "").strip().lower()
    if not value:
        return "unknown"
    if value.startswith("cc0"):
        return "cc0"
    if value.startswith("pdm"):
        return "pdm"
    for token in ("by-nc-nd", "by-nc-sa", "by-nc", "by-nd", "by-sa", "by"):
        if value == token or value.startswith("cc-" + token):
            return token
    return value


def commercial_use(license_name: str) -> str:
    token = normalize_license(license_name)
    if token in ("cc0", "pdm"):
        return "allowed"
    if token in ("by", "by-sa"):
        return "allowed_with_attribution"
    if token in ("by-nc", "by-nc-sa", "by-nc-nd"):
        return "non_commercial_only"
    if token in ("by-nd",):
        return "blocked"
    if token in ("all rights reserved", "proprietary"):
        return "blocked"
    return "unknown"


def commercial_ok(decision: str) -> bool:
    return decision in ("allowed", "allowed_with_attribution")


def search_url(query: str, media: str, licenses: list[str], page: int, page_size: int) -> str:
    if not query.strip():
        raise ValueError("query must not be empty")
    if media not in ("image", "audio"):
        raise ValueError("media must be image or audio")
    bad = [x for x in licenses if x not in LICENSES]
    if bad:
        raise ValueError("unknown licence(s): " + ", ".join(bad))
    query_str = urllib.parse.urlencode(
        {
            "q": query.strip(),
            "license": ",".join(licenses),
            "page": page,
            "page_size": max(1, min(20, page_size)),
        }
    )
    return f"{API_ROOT}/{media}/?{query_str}"


def fetch_json(url: str, timeout: float) -> dict:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        length = response.headers.get("Content-Length")
        if length and int(length) > MAX_RESPONSE_BYTES:
            raise RuntimeError("Openverse response exceeds the size limit")
        data = response.read(MAX_RESPONSE_BYTES + 1)
        if len(data) > MAX_RESPONSE_BYTES:
            raise RuntimeError("Openverse response exceeds the size limit")
    return json.loads(data.decode("utf-8"))


def item_to_reference(item: dict, media: str) -> dict | None:
    provider_id = item.get("id")
    if provider_id is None or str(provider_id).strip() == "":
        return None
    provider_id = str(provider_id)
    title = (item.get("title") or "").strip() or provider_id
    creator = (item.get("creator") or "").strip() or "unknown"
    license_name = normalize_license(item.get("license") or "unknown")
    source = (item.get("foreign_landing_url") or item.get("url") or "").strip()
    url = (item.get("url") or "").strip()
    if not url and not source:
        return None
    attribution = (item.get("attribution") or "").strip()
    if not attribution:
        attribution = f"{title} by {creator} ({license_name})"
    return {
        "provider": "openverse",
        "provider_id": provider_id,
        "title": title,
        "creator": creator,
        "source": source,
        "license": license_name,
        "license_url": (item.get("license_url") or "").strip(),
        "commercial_use": commercial_use(license_name),
        "attribution": attribution,
        "media_type": media,
        "url": url,
        "intent": "inspiration_only",
    }


def parse_response(payload: dict, media: str) -> list[dict]:
    results = payload.get("results")
    if not isinstance(results, list):
        raise ValueError("Openverse response has no results array")
    out = []
    for item in results:
        if isinstance(item, dict):
            ref = item_to_reference(item, media)
            if ref is not None:
                out.append(ref)
    return out


def board(items: list[dict]) -> dict:
    return {
        "schema": "er0s.reference-board.v1",
        "items": items,
        "attribution_required": [
            i["attribution"] for i in items if i["commercial_use"] == "allowed_with_attribution"
        ],
        "blocked": [i["provider_id"] for i in items if not commercial_ok(i["commercial_use"])],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Openverse reference search with licence metadata")
    parser.add_argument("--query")
    parser.add_argument("--media", choices=("image", "audio"), default="image")
    parser.add_argument(
        "--licenses",
        default=",".join(COMMERCIAL_LICENSES),
        help="comma-separated Openverse licence codes (default: commercial-safe set)",
    )
    parser.add_argument("--allow-noncommercial", action="store_true")
    parser.add_argument("--page", type=int, default=1)
    parser.add_argument("--page-size", type=int, default=20)
    parser.add_argument("--timeout", type=float, default=15.0)
    parser.add_argument("--from-json", help="parse a saved Openverse JSON response offline")
    parser.add_argument("--out")
    parser.add_argument("--board", action="store_true", help="wrap items in a reference board")
    parser.add_argument("--print-url", action="store_true")
    args = parser.parse_args()

    licenses = [x.strip().lower() for x in args.licenses.split(",") if x.strip()]
    bad = [x for x in licenses if x not in LICENSES]
    if bad:
        print("unknown licence(s): " + ", ".join(bad), file=sys.stderr)
        return 2
    if not args.allow_noncommercial and any(x not in COMMERCIAL_LICENSES for x in licenses):
        print(
            "non-commercial licences require --allow-noncommercial; "
            "default filter is commercial-safe: " + ",".join(COMMERCIAL_LICENSES),
            file=sys.stderr,
        )
        return 2

    if args.from_json:
        try:
            with open(args.from_json, "r", encoding="utf-8") as handle:
                payload = json.load(handle)
        except (OSError, json.JSONDecodeError) as exc:
            print(f"cannot read {args.from_json}: {exc}", file=sys.stderr)
            return 1
    else:
        if not args.query:
            print("--query is required unless --from-json is used", file=sys.stderr)
            return 2
        try:
            url = search_url(args.query, args.media, licenses, args.page, args.page_size)
            if args.print_url:
                print(url)
                return 0
            payload = fetch_json(url, args.timeout)
        except (ValueError, RuntimeError, urllib.error.URLError, TimeoutError) as exc:
            print(f"Openverse request failed: {exc}", file=sys.stderr)
            return 1

    try:
        items = parse_response(payload, args.media)
    except ValueError as exc:
        print(f"invalid Openverse response: {exc}", file=sys.stderr)
        return 1
    output = board(items) if args.board else items
    text = json.dumps(output, indent=2, ensure_ascii=False) + "\n"
    if args.out:
        with open(args.out, "w", encoding="utf-8") as handle:
            handle.write(text)
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
