"""Typed Python interface to the in-process Rust engine."""
from __future__ import annotations
import asyncio
import json
from os import PathLike
from typing import Any
from ._unrender import Native


class Page:
    def __init__(self, browser: Browser, result: dict[str, Any], session: str | None):
        self.browser, self.result, self.session = browser, result, session

    def markdown(self) -> str:
        data = self.result["data"]
        return data if isinstance(data, str) else json.dumps(data, ensure_ascii=False)

    def actions(self) -> list[dict[str, Any]]:
        return self.result["actions"]

    def links(self) -> list[dict[str, Any]]:
        return [action for action in self.actions() if action["role"] == "a"]

    def metrics(self) -> dict[str, Any]:
        return self.result["metrics"]

    def extract(self, goal: str = "main_content", **kwargs: Any) -> Page:
        return self.browser.open(self.result["final_url"], goal=goal,
                                 session=self.session, **kwargs)


def _goal(value: str) -> str:
    value = value.replace("-", "_")
    if value in {"title", "main_content", "text", "links", "tables", "metadata",
                 "forms", "images", "structured_data", "by_schema", "by_selector"}:
        return "extract_" + value
    return value


class Browser:
    def __init__(self, mode: str = "adaptive", fallback: str | None = "chromium",
                 headless: bool = True, executable: str | PathLike[str] | None = None):
        self.mode = mode
        self._native = Native(headless, fallback == "chromium", executable)

    def open(self, url: str, goal: str = "main_content", session: str | None = None,
             **options: Any) -> Page:
        execution = {"mode": self.mode, **options.pop("execution", {})}
        request = dict(url=url, goal=_goal(goal), session=session,
                       execution=execution, **options)
        result = json.loads(self._native.execute(json.dumps(request, allow_nan=False)))
        return Page(self, result, session)

    def snapshot(self, session: str) -> dict[str, Any]:
        return json.loads(self._native.state(session, "snapshot"))

    def diff(self, session: str) -> dict[str, Any]:
        return json.loads(self._native.state(session, "diff"))

    def close_session(self, session: str) -> None:
        self._native.state(session, "close")

    def close(self) -> None:
        self._native.close()

    def __enter__(self) -> Browser:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()


class AsyncPage:
    def __init__(self, page: Page):
        self._page = page
        self.result = page.result

    async def extract(self, goal: str = "main_content", **options: Any) -> AsyncPage:
        return AsyncPage(await asyncio.to_thread(self._page.extract, goal, **options))

    def markdown(self) -> str:
        return self._page.markdown()

    def actions(self) -> list[dict[str, Any]]:
        return self._page.actions()

    def metrics(self) -> dict[str, Any]:
        return self._page.metrics()

    def links(self) -> list[dict[str, Any]]:
        return self._page.links()


class AsyncBrowser:
    def __init__(self, **options: Any):
        self._browser = Browser(**options)

    async def open(self, url: str, **options: Any) -> AsyncPage:
        return AsyncPage(await asyncio.to_thread(self._browser.open, url, **options))

    async def snapshot(self, session: str) -> dict[str, Any]:
        return await asyncio.to_thread(self._browser.snapshot, session)

    async def diff(self, session: str) -> dict[str, Any]:
        return await asyncio.to_thread(self._browser.diff, session)

    async def close_session(self, session: str) -> None:
        await asyncio.to_thread(self._browser.close_session, session)

    async def close(self) -> None:
        await asyncio.to_thread(self._browser.close)

    async def __aenter__(self) -> AsyncBrowser:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()
