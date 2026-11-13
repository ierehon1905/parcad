#!/usr/bin/env python3
"""A tool-calling loop against an OpenAI-compatible gateway, for the models
whose own CLI cannot be used.

OpenCode 2.0.29's `opencode run` hangs as soon as any MCP server is configured
— a dead port and a local stdio command hang the same way, and nothing ever
reaches the socket — so the models it reaches are driven here instead: the same
parcad tool list, the same prompt, the same transcript shape, and one loop for
all of them. The harness is not Claude Code, and the results say so.

The key is read from the file OpenCode keeps it in and sent in a header; it is
never printed, logged or written to a transcript.
"""
import json
import pathlib
import time
import uuid
import urllib.error
import urllib.request

AUTH = pathlib.Path.home() / ".local/share/opencode/auth.json"
BASES = {"opencode": "https://opencode.ai/inference/v1",
         "opencode-go": "https://opencode.ai/inference/go/v1"}
MAX_STEPS = 40
MAX_RESULT_CHARS = 50_000     # what Claude Code shows a model, so the arms match


def key_for(provider):
    auth = json.loads(AUTH.read_text())
    for name in (provider, "opencode-go", "opencode"):
        entry = auth.get(name) or {}
        if entry.get("key"):
            return entry["key"]
    raise RuntimeError(f"no stored key for {provider}; `opencode auth login` first")


def as_openai_tools(listed):
    out = []
    for tool in listed:
        schema = dict(tool.get("inputSchema") or {"type": "object", "properties": {}})
        schema.pop("$schema", None)
        out.append({"type": "function", "function": {
            "name": tool["name"],
            "description": (tool.get("description") or "")[:4000],
            "parameters": schema}})
    return out


def post(url, key, body, timeout=300, session=None):
    request = urllib.request.Request(
        url, data=json.dumps(body).encode(), method="POST",
        headers={"Content-Type": "application/json", "Authorization": f"Bearer {key}",
                 # Cloudflare in front of the gateway answers 1010 to a bare
                 # urllib client; a plain client name is enough and carries
                 # nothing about who is running it.
                 "User-Agent": "parcad-bench/1.0", "Accept": "application/json",
                 # The Go endpoint refuses a request with no session to route it
                 # by: "missing x-opencode-session". One per trial.
                 "x-opencode-session": session or uuid.uuid4().hex})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as reply:
            return json.loads(reply.read().decode())
    except urllib.error.HTTPError as e:
        detail = e.read().decode(errors="replace")[:400]
        raise RuntimeError(f"gateway answered {e.code}: {detail}") from None


def run(model, prompt, parcad, instructions=""):
    """Drive `model` over parcad's tools. Returns (transcript lines, final text)."""
    provider, name = model.split("/", 1)
    key = key_for(provider)
    url = f"{BASES.get(provider, BASES['opencode'])}/chat/completions"
    tools = as_openai_tools(parcad.request("tools/list", {}).get("tools", []))
    session = uuid.uuid4().hex
    messages = []
    if instructions:
        messages.append({"role": "system", "content": instructions})
    messages.append({"role": "user", "content": prompt})
    lines = []
    final = ""
    for _ in range(MAX_STEPS):
        reply = post(url, key, {"model": name, "messages": messages, "tools": tools},
                     session=session)
        choice = (reply.get("choices") or [{}])[0]
        message = choice.get("message") or {}
        calls = message.get("tool_calls") or []
        text = message.get("content") or ""
        blocks = ([{"type": "text", "text": text}] if text else []) + [
            {"type": "tool_use", "id": c.get("id"), "name": c["function"]["name"],
             "input": _arguments(c)} for c in calls]
        lines.append({"type": "assistant", "message": {"content": blocks}})
        messages.append({"role": "assistant", "content": text or None,
                         "tool_calls": calls} if calls else
                        {"role": "assistant", "content": text})
        if not calls:
            final = text
            break
        for call in calls:
            got = _call(parcad, call)
            lines.append({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": call.get("id"), "content": got[:2000]}]}})
            messages.append({"role": "tool", "tool_call_id": call.get("id"), "content": got})
    lines.append({"type": "result", "result": final})
    return lines, final


def _arguments(call):
    try:
        return json.loads(call["function"].get("arguments") or "{}")
    except ValueError:
        return {"_unparsed": call["function"].get("arguments", "")[:400]}


def _call(parcad, call):
    name = call["function"]["name"]
    try:
        got = parcad.call(name, **_arguments(call))
        text = json.dumps(got, ensure_ascii=False)
    except Exception as e:
        return f"{type(e).__name__}: {e}"[:MAX_RESULT_CHARS]
    if len(text) > MAX_RESULT_CHARS:
        return text[:MAX_RESULT_CHARS] + "\n… the rest of this reply was too long to show."
    return text
