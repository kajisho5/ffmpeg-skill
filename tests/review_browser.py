"""Optional browser regressions for the local editor and its portable HTML.

Run python3 tests/review_browser.py target/release/ffmpeg-skill with Playwright,
Chromium, FFmpeg (flite) and a build containing the WebAssembly planner.
All media is generated inside a temporary directory.
"""
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from playwright.sync_api import sync_playwright


def fixtures(at):
    def ffmpeg(*args):
        subprocess.run(["ffmpeg", "-v", "error", *args], cwd=at, check=True)

    speech = ("flite=text='The quick brown fox jumps over the lazy dog':voice=slt,"
              "aresample=48000,apad=whole_dur=4,atrim=0:4,aloop=loop=2:size=192000")
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=12", "-f", "lavfi",
           "-i", speech, "-t", "12", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "talk.mp4")
    (at / "talk.srt").write_text("".join(
        f"{i+1}\n00:00:{4*i:02},050 --> 00:00:{4*i+2:02},000\n{word} fox.\n\n"
        for i, word in enumerate(["One", "Two", "Three"])), encoding="utf-8")


def render(app, at, name, *more):
    args = ["make", "short", "talk.mp4", "--captions", "talk.srt", "--language", "en",
            "--no-picture", "--details", "--json", "--page", "-o", name+".mp4"]
    return json.loads(subprocess.check_output([app, *args, *more], cwd=at))


def portable(browser, at, width):
    mobile = width < 500
    page = browser.new_page(viewport={"width": width, "height": 844}, has_touch=mobile, locale="en-US")
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_content((at / "trimmed.html").read_text(encoding="utf-8"))
    page.wait_for_function("typeof plan !== 'undefined' && !!plan && !asking")
    js = page.evaluate
    assert not js("engine.blind") and js("document.body.scrollWidth<=innerWidth")
    assert js("stamp(3601.234)") == "1:00:01.234"
    for key in ("undo", "redo", "help"):
        button = page.locator("#"+key)
        assert button.is_visible() and button.get_attribute("aria-label")
    assert page.is_disabled("#undo") and page.is_disabled("#redo")
    page.locator(".times button").nth(2).click()
    assert js("view==='source' && pos===8.05")
    if mobile:
        page.locator(".tabs button").last.tap()
    original = js("plan.kept")
    page.click(".gaps summary")
    index = js("plan.pause_gaps.findIndex(g=>g[0]>1 && g[0]<4)")
    assert index >= 0, original
    restore = page.locator(".gaps button").nth(index)
    if mobile:
        restore.tap()
    else:
        restore.press("Enter")
    page.wait_for_function("!asking")
    if not mobile:
        assert restore.evaluate("e=>document.activeElement===e")
    restored = js("plan.kept")
    assert len(restored) == len(original)-1 and original[-1] == restored[-1]
    edit, times = js("edit"), js("plan.cut_times")
    for key, expected in [("undo", original), ("redo", restored)]:
        (page.tap if mobile else page.click)("#"+key)
        page.wait_for_function("!asking")
        assert js("plan.kept") == expected
    restore.click()
    page.wait_for_function("!asking")
    assert js("plan.kept") == original

    # Both clipboard routes fail. A selectable copy must remain available.
    js("""Object.defineProperty(navigator,'clipboard',{value:{writeText:async()=>{throw Error('denied')}}});
          document.execCommand=()=>false; true""")
    page.click("#copyCuts")
    copied = page.locator("#manual textarea").input_value()
    assert copied.startswith("talk.mp4\nSource in") and len(copied.splitlines()) == len(original)+2
    page.click("#manual button")
    js("document.execCommand=()=>true; true")
    page.click("#copyCuts")
    assert not page.locator("#manual").count()
    js("navigator.clipboard.writeText=async x=>window.copied=x;document.execCommand=()=>{throw Error()};true")
    page.click("#copyCuts")
    assert js("window.copied") == copied

    # A previous cut outside the selection must have no bearing on the inside.
    for cuts in [[[1,2]], [[1,2],[4,5]], [[0,1],[2,4]], [[3,4]]]:
        js("cuts=>set({cut:cuts,pauses:true})", cuts)
        page.wait_for_function("!asking")
        js("TIMES.only(0,3)")
        page.wait_for_function("!asking")
        assert js("edit.only") == [[0,3]] and not js("edit.cut")
        js("step(-1)")
        assert js("edit.cut") == cuts
    assert not errors, errors
    page.close()
    return edit, times


def keyboard(browser, at):
    """Choose, take out, put back and correct words with keys alone, and what a screen reader is told of it."""
    page = browser.new_page(viewport={"width": 1280, "height": 844}, locale="en-US")
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_content((at / "trimmed.html").read_text(encoding="utf-8"))
    page.wait_for_function("typeof plan !== 'undefined' && !!plan && !asking")
    js, press = page.evaluate, page.keyboard.press
    words = [w[0].strip() for w in js("about.words")]
    assert words == ["One", "fox.", "Two", "fox.", "Three", "fox."], words

    def on():
        """The word with the focus, as it is told: its name, and whether it is selected."""
        page.wait_for_function("!asking")
        return js("(w=>w.role==='option'?[+w.dataset.i,w.getAttribute('aria-label')||w.textContent,w.getAttribute('aria-selected')==='true']:w.tagName)(document.activeElement)")

    stops = "[...document.querySelectorAll('#said [tabindex=\"0\"]')].map(e=>e.closest('.row')===rows[%d].row)"
    for _ in range(40):
        press("Tab")
        if js("document.activeElement.classList.contains('w')"):
            break
    assert on() == [0, "One", False] and js("getComputedStyle(document.activeElement).outlineStyle") == "solid"
    # one word and the two buttons of its row, not every word and every row
    assert js(stops % 0) == [True] * 3
    press("ArrowLeft")
    assert on() == [0, "One", True]
    press("ArrowRight")
    assert on() == [1, "fox.", True] and js("sel") == [1, 1] and page.locator("#pop").is_visible()
    assert abs(js("pos-about.words[1][1]")) < 0.05
    press("ArrowDown")
    assert on()[0] == 3 and js(stops % 1) == [True] * 3
    press("ArrowUp")
    assert on()[0] == 1
    press("Shift+ArrowRight")
    press("Shift+ArrowRight")
    assert js("sel") == [1, 3] and on() == [3, "fox.", True]
    press("Shift+ArrowLeft")
    assert js("sel") == [1, 2] and js("[...document.querySelectorAll('#said [aria-selected=true]')].length") == 2

    # out, and back, from the same place
    press("Escape")
    assert js("sel") is None and page.locator("#pop").is_hidden() and on() == [2, "Two", False]
    press("Delete")
    assert on() == [2, "Two, taken out", False] and js("stays()[2]") is False
    assert js("document.getElementById('told').textContent") == "Taken out: Two"
    press("Delete")
    assert on() == [2, "Two", False] and js("stays()[2]") is True

    # a correction, one that is given up, and the focus after each
    press("Enter")
    assert on() == "INPUT" and js("document.activeElement.parentElement.getAttribute('role')") == "none"
    page.keyboard.type("Too")
    press("Enter")
    assert on() == [2, "Too, changed", False] and js("edit.fix.length") == 1
    press("Enter")
    page.keyboard.type("Tow")
    press("Escape")
    assert on() == [2, "Too, changed", False] and js("edit.fix.length") == 1
    # a button of the small window
    press("ArrowRight")
    page.locator("#pop button").first.focus()
    press("Enter")
    assert on() == [3, "fox., taken out", False]

    # out of the list the arrows are frames
    press("Tab")
    assert on() == "BUTTON"
    before = js("pos")
    press("ArrowRight")
    assert js("sel") is None and abs(js("pos") - before - 1 / js("fps()")) < 0.005

    # with the pointer a word is chosen as ever, takes no focus, and the arrows stay frames
    page.locator(".w").nth(4).click()
    assert js("sel") == [4, 4] and on() == "BODY"
    before = js("pos")
    press("ArrowRight")
    assert js("sel") == [4, 4] and abs(js("pos") - before - 1 / js("fps()")) < 0.005
    page.locator(".w").nth(5).click(modifiers=["Shift"])
    assert js("sel") == [4, 5]
    tree = page.locator("#said").aria_snapshot()
    assert 'listbox "Row 2"' in tree and 'option "Too, changed"' in tree and "[selected]" in tree, tree

    # from a choice made with the pointer the keys go on where it ended
    def to_word():
        page.locator("#said .times button").first.focus()
        for _ in range(12):
            if js("document.activeElement.classList.contains('w')"):
                return
            press("Tab")
        raise AssertionError("no word got the focus: " + js("document.activeElement.outerHTML.slice(0,200)"))

    page.locator(".w").nth(3).click()
    to_word()
    press("Shift+ArrowRight")
    assert js("sel") == [3, 4], js("sel")
    page.locator(".w").nth(1).hover()
    page.mouse.down()
    page.locator(".w").nth(2).hover()
    page.mouse.up()
    assert js("sel") == [1, 2] and js("at") == 2
    press("Escape")

    # a click on another word while one is corrected: the keys are on the other one
    page.locator(".w").nth(0).dblclick()
    assert on() == "INPUT"
    page.locator(".w").nth(5).click()
    assert js("[at, sel]") == [5, [5, 5]] and js(stops % 2) == [True] * 3
    press("Escape")

    # what is refused is not told as done
    js("document.getElementById('told').textContent=''; true")
    edit = js("JSON.stringify(edit)")
    js("sel=[0,5]; words(); true")
    press("Delete")
    page.wait_for_function("!asking")
    assert js("JSON.stringify(edit)") == edit and js("document.getElementById('told').textContent") == ""

    # a stretch of time keeps its own small window while the words scroll
    to_word()
    press("ArrowLeft")
    press("x")
    assert js("!!range")
    before = page.locator("#pop").inner_text()
    js("$('said').dispatchEvent(new Event('scroll')); true")
    assert page.locator("#pop").is_hidden() or page.locator("#pop").inner_text() == before
    press("Escape")

    # a word that goes on in the next line leaves no line out
    js('''about.rows=[[0,6,1]]; about.unspaced=true; at=0; sel=null;
          about.words.forEach((w,i)=>w[0]="\u6e2f\u306e\u53e4\u3044\u8239\u3092\u5857\u308b\u4eba\u305f\u3061".repeat(i===3?3:1)); transcript(); words(); true''')
    lines = js("[...new Set(spans.flatMap(w=>[...w.getClientRects()].map(r=>Math.round(r.top))))].length")
    assert js("spans[3].getClientRects().length") > 1 and lines > 3, (lines, js("spans.map(w=>w.textContent)"))
    has = "[...spans[at].getClientRects()].map(r=>Math.round(r.top + document.getElementById('said').scrollTop))"
    js("spans[0].focus(); true")
    for key in ("ArrowDown", "ArrowUp"):
        for _ in range(lines):
            old, was = js(has), js("at")
            press(key)
            new = js(has)
            if js("at") == was:
                break
            step = min(new) - max(old) if key == "ArrowDown" else min(old) - max(new)
            assert step <= 30, (key, was, old, new)
        ends = js("(all=>[Math.min(...all),Math.max(...all)])(spans.flatMap(w=>[...w.getClientRects()].map(r=>Math.round(r.top + document.getElementById('said').scrollTop))))")
        assert ends[key == "ArrowDown"] in js(has), (key, ends, js(has))
    js("about.rows=undefined; about.unspaced=false; true")

    # from right to left, past a number and a Latin word
    js("""about.words.forEach((w,i)=>w[0]=["\u05e9\u05dc\u05d5\u05dd","\u05db\u05df","2024","\u05d8\u05d5\u05d1","ok","\u05dc\u05d0"][i]);
          at=0; sel=null; transcript(); words(); true""")
    js("spans[0].focus(); true")
    for i in range(1, 6):
        press("ArrowLeft")
        assert js("at") == i, (i, js("at"))
    press("ArrowRight")
    assert js("at") == 4
    assert not errors, errors
    page.close()


def live(browser, app, at):
    proc = subprocess.Popen([app, "review", "talk.mp4", "--no-open", "--language", "en",
                             "--captions", "talk.srt"], stdout=subprocess.PIPE, text=True, cwd=at)
    page = browser.new_page()
    try:
        page.goto(proc.stdout.readline().strip())
        page.wait_for_function("!!plan && about.ready && !asking", timeout=90000)
        js = page.evaluate

        def size():
            return subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "stream=width,height",
                "-select_streams", "v:0", "-of", "csv=p=0", js("made.output")], cwd=at, text=True).strip()

        js("change({frame:'16:9',only:[[0,3]],title:'first'})")
        page.wait_for_function("!asking")
        page.click("#make")
        page.wait_for_function("job && job.running")
        js("change({frame:'1:1',only:[[0,1.5]],title:'other'})")
        page.wait_for_function("!!made && !job.running", timeout=90000)
        assert js("made.of!==JSON.stringify(edit) && view!=='done' && JSON.parse(made.of).title==='first'")
        old = js("made.kept")
        assert size() == "1920,1080"
        page.click("#undo")
        page.wait_for_function("!asking")
        assert js("made.of===JSON.stringify(edit)")
        page.click("#redo")
        page.wait_for_function("!asking")
        page.click("#make")
        page.wait_for_function("made && !job.running && made.of===JSON.stringify(edit)", timeout=90000)
        assert size() == "1080,1080" and old != js("made.kept")
        js("finish()")
    finally:
        page.close()
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=15)


def mandarin(browser, app, at):
    (at / "draft.srt").write_text(
        "1\n00:00:01,000 --> 00:00:03,000\n口播素菜\n\n"
        "2\n00:00:04,000 --> 00:00:06,000\n改刀滿意\n", encoding="utf-8")
    (at / "terms.txt").write_text("口播素材\n改到滿意\n", encoding="utf-8")
    proc = subprocess.Popen([app,"review","talk.mp4","--no-open","--language","zh",
                             "--edit","{}","--captions","draft.srt","--glossary","terms.txt"],
                            stdout=subprocess.PIPE,text=True,cwd=at)
    page = browser.new_page(viewport={"width":390,"height":844})
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    try:
        page.goto(proc.stdout.readline().strip())
        page.wait_for_function("!!plan && about.ready && !asking", timeout=90000)
        page.evaluate("set({only:[[0.5,6.5]],cut:[[3,4]],pauses:true})")
        page.wait_for_function("!asking")
        times = page.evaluate("plan.cut_times")
        words = page.evaluate("about.words")
        use = page.locator("#terms .accept")
        assert use.count() == 2 and not page.evaluate("edit.fix")
        page.locator("#terms button").first.click()
        assert page.evaluate("view==='source'")
        use.first.click()
        page.wait_for_function("!asking")
        assert use.count() == 1
        page.click("#undo")
        assert use.count() == 2
        page.click("#redo")
        use.first.click()
        page.wait_for_function("!asking")
        assert use.count() == 0
        edit = page.evaluate("edit")
        assert not edit.get("full_transcript")  # supplied cues do not invoke a recognizer
        assert page.evaluate("plan.cut_times") == times
        assert "--captions draft.srt --language zh" in page.evaluate("command()")
        page.evaluate("finish()")
        page.wait_for_function("!document.getElementById('room')")
        assert not errors, errors
    finally:
        page.close()
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=15)
    (at/"corrected.json").write_text(json.dumps(edit),encoding="utf-8")
    (at/"share").mkdir()
    doc = json.loads(subprocess.check_output([app,"make","short","talk.mp4","--captions","draft.srt",
        "--language","zh","--edit","corrected.json","--page","--no-picture","--details","--json",
        "-o","share/corrected.mp4"],cwd=at))
    assert doc["cut_times"] == times
    assert "".join(c[2] for c in doc["captions"]).replace(" ","").replace("\n","") == "口播素材改到滿意"
    page = browser.new_page()
    page.set_content((at/"share"/"corrected.html").read_text(encoding="utf-8"))
    page.wait_for_function("!!plan && !asking")
    assert page.evaluate("edit") == edit and page.evaluate("about.words") == words
    assert "<PATH_TO:talk.mp4>" in page.locator("#external").inner_text()
    assert "<PATH_TO:talk.mp4>" in page.evaluate("command()")
    assert "<PATH_TO:draft.srt>" in page.locator("#external").inner_text()
    assert "<PATH_TO:draft.srt>" in page.evaluate("command()")
    assert "".join(page.locator(".row p").all_text_contents()) == "口播素材改到滿意"
    page.close()


def replay_srt(browser, app, at):
    """Run the actual handoff after changing a title without a speech model."""
    import shlex
    (at/"captions.srt").write_text("1\n00:00:00,500 --> 00:00:02,800\n日本語の字幕\n\n"
                                  "2\n00:00:03,000 --> 00:00:05,500\n講演の続き\n", encoding="utf-8")
    def render_to(name, *args):
        return json.loads(subprocess.check_output([app, "make", "short", "talk.mp4", *args,
            "--no-picture", "--json", "--details", "-o", name+".mp4"], cwd=at))
    first = render_to("handoff", "--only", "0-5", "--captions", "captions.srt", "--keep-pauses",
                      "--keep-ums", "--for", "youtube", "--frame", "16:9", "--page")
    page = browser.new_page(locale="en-US")
    page.set_content((at/"handoff.html").read_text(encoding="utf-8"))
    page.wait_for_function("typeof plan !== 'undefined' && !!plan && !asking")
    page.evaluate("""Object.defineProperty(navigator,'clipboard',{value:{writeText:async x=>window.copied=x}});
                     true""")
    page.fill("#title", "講演会")
    page.wait_for_function("!asking")
    page.click("#make")
    page.wait_for_function("!!window.copied")
    command = page.evaluate("window.copied").splitlines()[-1]
    page.close()
    args = shlex.split(command)
    assert args[:4] == ["ffmpeg-skill","make","short","talk.mp4"], command
    assert args[args.index("--captions")+1] == "captions.srt" and "講演会" in command, command
    second = render_to("replay", *args[4:])
    assert first["captions"] and first["captions"] == second["captions"], (first["captions"],second["captions"])
    assert first["cut_times"] == second["cut_times"]


def question(browser, app, at):
    """The one screen an agent asks on: played, answered by keys, and handed back."""
    asked = {"opening": [{"title": "The second", "from": 3, "why": "the point first"}, {"from": 1}], "unsure": [5]}

    def review(*more):
        return json.loads(subprocess.check_output([app, "review", "talk.mp4", *more, "--json"], cwd=at))
    for width in [1100, 390]:
        doc = review("--ask", json.dumps(asked), "--captions", "talk.srt", "--language", "en", "--no-open", "--overwrite")
        page = browser.new_page(viewport={"width": width, "height": 844}, locale="en-US")
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(doc["address"])
        # a browser without H.264 has a copy made first
        page.wait_for_function("plans.length === 2 && cards.every(c => c.back) && !$('note').textContent", timeout=60000)
        js = page.evaluate
        assert js("document.documentElement.scrollWidth <= innerWidth")
        page.keyboard.press("Tab")
        page.keyboard.press("ArrowRight")
        assert js("picked === 1")
        page.locator(".shot button").first.click()
        page.wait_for_function("now && now.i === 0 && V[now.k].currentTime > plans[0].kept[0][0] + .3")
        short = js("plans[0].seconds")
        # played again before the new plans are there: the old ones end with them
        waits = []
        page.route("**/plans", lambda route: waits.append(route))
        page.get_by_text("Leave in", exact=True).click()
        page.locator(".shot button").first.click()
        page.wait_for_function("now && now.i === 0")
        waits[0].continue_()
        page.wait_for_function(f"plans[0].seconds > {short}")
        assert js("!now")
        page.fill("#wish", "larger captions")
        page.keyboard.press("Enter")
        page.wait_for_selector(".end")
        answer = review("--answer")
        assert [answer[k] for k in ("opening", "cut", "wish", "by")] == [1, [], "larger captions", "you"], answer
        assert not errors, errors
        page.close()


def main(app):
    with tempfile.TemporaryDirectory() as folder, sync_playwright() as playwright:
        at = Path(folder)
        fixtures(at)
        before = render(app, at, "trimmed")
        browser = playwright.chromium.launch(executable_path=shutil.which("chromium"), headless=True)
        for width in [1280, 390, 320]:
            edit, times = portable(browser, at, width)
        keyboard(browser, at)
        restored = render(app, at, "restored", "--edit", json.dumps(edit))
        assert restored["cut_times"] == times
        pause = next(c for c in restored["conditions"] if c["name"] == "longest_pause")
        assert pause["result"] == "pass" and pause["got"] <= 0.7, pause
        delta = before["kept"][1][0] - before["kept"][0][1]
        for i in [1,2]:
            shift = restored["captions"][i][0] - before["captions"][i][0]
            assert abs(shift-delta) < .002, (shift, delta)
        replay_srt(browser, app, at)
        live(browser, app, at)
        question(browser, app, at)
        mandarin(browser, app, at)
        browser.close()
        print("ok    shared review, words by keys alone, mobile history, clipboard, source times, restored pauses, live render and a question")


if __name__ == "__main__":
    main(Path(sys.argv[1]).absolute())
