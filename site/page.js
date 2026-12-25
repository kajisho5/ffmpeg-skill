const $ = id => document.getElementById(id), still = matchMedia('(prefers-reduced-motion: reduce)').matches;
document.querySelectorAll('[data-copy]').forEach(b => {
  const was = b.textContent;
  b.onclick = async () => {
    const from = $(b.dataset.copy);
    try { await navigator.clipboard.writeText(from.textContent.trim()); b.textContent = b.dataset.done; } catch { getSelection().selectAllChildren(from); b.textContent = b.dataset.hand; }
    setTimeout(() => b.textContent = was, 1600);
  };
});

/* the four things to ask for */
const asks = [...$('pick').children], shots = [...$('shot').children];
asks.forEach((b, k) => b.onclick = () => {
  asks.forEach((o, i) => { o.setAttribute('aria-pressed', i === k); shots[i].classList.toggle('on', i === k); shots[i].toggleAttribute('aria-hidden', i !== k); });
  $('call').textContent = b.dataset.call;
});

$('open').onclick = e => { const f = document.createElement('iframe'); f.src = e.currentTarget.dataset.src; f.title = 'ffmpeg-skill review'; $('desk').replaceChildren(f); };

/* the wish is typed in time with the film, which begins again when it is said */
const film = $('film'), q = $('q'), text = [...q.dataset.say];
if (still) film.pause();
else {
  film.play().catch(() => {});
  setInterval(() => {
    const t = film.currentTime, n = Math.min(text.length, Math.floor((t - 0.5) / 3.2 * text.length)), empty = n < 1 || t > film.duration - 0.5;
    q.className = empty ? 'dim' : '';
    q.textContent = empty ? q.dataset.empty : text.slice(0, n).join('');
  }, 60);
  new IntersectionObserver(all => all.forEach(e => e.isIntersecting ? film.play().catch(() => {}) : film.pause())).observe(film);
}
