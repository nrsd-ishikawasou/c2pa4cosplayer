<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 編集の画面の中央（第4章 9.1・9.2・9.4、第10章 DD-10-5）。描画は中心の preview の結果を重ねるだけ。
  // ポインターのイベントで選ぶ・動かす・大きさ・回転。吸着の線。キーの割り当て（9.3）。数で入れる欄は Inspector。
  import { fileSrc } from '$lib/runtime';
  import { commands } from '$lib/bindings';
  import { sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { actionFor, detectPlatform, isTyping } from '$lib/keymap';
  import {
    align,
    angleFromHandle,
    centerShift,
    clampOrigin,
    distribute,
    fitZoom,
    fromFrame,
    hitRotated,
    nextZoom,
    nudge,
    scaleFromHandle,
    snapDistancePx,
    snapEdges,
    snapRotation,
    stepOrigin,
    toFrame,
    zoomOrigin,
    type AlignKind,
  } from '$lib/geometry';
  import Button from '$components/Button.svelte';
  import Icon from '$components/Icon.svelte';
  import type { T } from '$lib/bindings';
  type Block = T.core_render.snapshot.Block;
  type EditTarget = T.app_client.commands.editor.EditTarget;
  type PreviewOut = T.app_client.commands.editor.PreviewOut;
  type PreviewBlock = T.app_client.commands.editor.PreviewBlock;
  type Template = T.core_work.model.Template;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  let {
    target,
    template,
    selected = $bindable<string[]>([]),
    selectedLayer = $bindable<string | null>(null),
    readonly = false,
    compare = $bindable(false),
    onchange,
    onchangeMany,
    onaction,
  }: {
    target: EditTarget;
    template: Template | null;
    selected?: string[];
    /** 選んだ層（まとまりをもう1度押すと押した所の層。第4章 9.1）。 */
    selectedLayer?: string | null;
    /** 読むだけで開いた作業（第4章 11.7）。動かさない。 */
    readonly?: boolean;
    /** 前後の比較の間（可視署名を隠す。キーの `\` と、G-25 の「前後を比べる」を押す間。第4章 9.2。決め121）。 */
    compare?: boolean;
    /** 変更を中心へ（apply_edit の op）。 */
    onchange: (op: EditOp) => Promise<void>;
    /** 複数の変更を1段で（apply_edits。矢印キー・ドラッグ・揃え。決め50）。 */
    onchangeMany?: (ops: EditOp[]) => Promise<void>;
    onaction?: (a: string) => void;
  } = $props();
  /** 揃えに選んだ層（同じまとまりの物だけ。Shift で足す）。 */
  let layerSel = $state<string[]>([]);
  /** 写真から拾う色を待っている時の返し先（決め61）。 */
  let picking: ((c: string | null) => void) | null = null;
  let pickArmed = $state(false);
  /** 今の押しがスペースを押しながらの表示の移しか（その押しの click では色を拾わない。決め190）。 */
  let pressPanned = false;
  /** ドラッグの間の画面の上のずらし（描き直さない。第4章 9.4）。 */
  let dragDelta = $state<{ dx: number; dy: number } | null>(null);

  async function send(ops: EditOp[]) {
    if (readonly || ops.length === 0) return;
    if (ops.length === 1 || !onchangeMany) {
      for (const op of ops) await onchange(op);
    } else await onchangeMany(ops);
  }

  /** 次に押した点の色を中心に拾わせる（元の写真から sRGB。Linux のプレビューは画面の色空間なので絵から拾わない）。 */
  export function pickColor(): Promise<string | null> {
    picking?.(null);
    pickArmed = true;
    return new Promise((done) => {
      picking = (c) => {
        picking = null;
        pickArmed = false;
        done(c);
      };
    });
  }

  const platform = detectPlatform();
  let el = $state<HTMLDivElement | null>(null);
  let width = $state(800);
  let height = $state(600);
  let zoom = $state(0);
  let origin = $state<[number, number]>([0, 0]);
  let out = $state<PreviewOut | null>(null);
  let drag: {
    kind: 'move' | 'scale' | 'rotate';
    id: string;
    startX: number;
    startY: number;
    rect: [number, number, number, number];
    moved: boolean;
  } | null = null;
  /** 寄せの線（`.stage` の中の座標。画面の画素）。 */
  let guides = $state<{ x: number | null; y: number | null }>({ x: null, y: null });
  /** 原本の写真の大きさ（中心の答え）。倍率は原本の画素の基準（第4章 9.3 の表の「等倍」。ui の決め120）。 */
  const photo = $derived(out?.photo_px ? { w: out.photo_px[0], h: out.photo_px[1] } : { w: 0, h: 0 });
  /** 今の答えを描いた時の見え方（倍率と原点）。写真・切り出し・まとまりはこの見え方の座標（`.stage` の中）で置く。 */
  let shown = $state<{ z: number; o: [number, number] }>({ z: 0, o: [0, 0] });
  /** スペースを押している間（表示を動かす。第4章 9.3 の表）。 */
  let spaceHeld = $state(false);
  /** 表示を動かす途中：押した点と、押した時の原点。 */
  let panStart: { x: number; y: number; o: [number, number] } | null = null;
  /** 動かす間の画面の上のずらし（描き直さない。第4章 9.4）。 */
  let pan = $state({ dx: 0, dy: 0 });
  /** 写真が枠より小さい向きは真ん中に置く。 */
  const shift = $derived(centerShift({ w: width, h: height }, photo, zoom));
  /** `.stage` の変換：描いた時の見え方の絵を、新しい答えが来るまで今の見え方へ動かし・伸ばす（ちらつかない）。 */
  const stageK = $derived(shown.z > 0 && zoom > 0 ? zoom / shown.z : 1);
  const stageT = $derived({
    x: shift.x + (shown.o[0] - origin[0]) * zoom + pan.dx,
    y: shift.y + (shown.o[1] - origin[1]) * zoom + pan.dy,
  });
  let version = $state(0);

  export function refresh() {
    version++;
  }
  // 窓が別の画面へ移った時・画面の ICC が変わった時（較正のやり直し等）は、見えているプレビューを求め直す（第4章 9.4。
  // Linux の WebKitGTK は画面の色を合わせないので、中心が窓の画面の ICC で作る。ui の段1設計 決め118）。見えている間、
  // 2秒（初期値）ごとと窓が前に出た時に比べる。前の呼びが返るまで次を呼ばない
  const DISPLAY_CHECK_MS = 2000;
  $effect(() => {
    let busy = false;
    const check = async () => {
      if (busy || document.visibilityState === 'hidden') return;
      busy = true;
      try {
        if (await commands.display_changed()) refresh();
      } catch {
        /* 確かめの誤りは捨てる（プレビューは今のまま） */
      } finally {
        busy = false;
      }
    };
    const timer = setInterval(() => void check(), DISPLAY_CHECK_MS);
    const onFocus = () => void check();
    window.addEventListener('focus', onFocus);
    return () => {
      clearInterval(timer);
      window.removeEventListener('focus', onFocus);
    };
  });
  // 後から来た古い求めの答えは捨てる（答えと描いた時の見え方が食い違わない）
  let previewSeq = 0;
  $effect(() => {
    void version;
    const tg = target;
    const z = zoom;
    const o = origin;
    const n = ++previewSeq;
    commands
      .preview(tg, { width, height, scale: z, origin: o }, null)
      .then((r) => {
        if (n !== previewSeq) return;
        out = r;
        // 中心は倍率を0.01 より小さくしない（core-work の Editor::preview）ので、描いた時の見え方も同じにする
        shown = { z: Math.max(0.01, z), o };
      })
      .catch(() => undefined);
  });
  // 写真の大きさが初めて分かった時は全体を表示する
  $effect(() => {
    if (zoom === 0 && photo.w > 0 && photo.h > 0) zoom = fitZoom({ w: width, h: height }, photo);
  });
  // 窓が前から外れるとスペースを離した知らせが来ないことがある
  $effect(() => {
    const release = () => (spaceHeld = false);
    window.addEventListener('blur', release);
    return () => window.removeEventListener('blur', release);
  });
  $effect(() => {
    if (!el) return;
    const ro = new ResizeObserver(() => {
      width = el!.clientWidth;
      height = el!.clientHeight;
      // 大きさが変わったら原点を今の大きさで写真の中に収め直す（写真の端より先を見せず、動かせない向きを押せなくする。
      // 第4章 9.2。ui の段1設計 決め258）。値が変わった時だけ置く
      const o = clampOrigin(origin, { w: width, h: height }, photo, zoom);
      if (o[0] !== origin[0] || o[1] !== origin[1]) origin = o;
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  function blockOf(id: string): Block | undefined {
    return template?.blocks.find((b) => b.id === id);
  }
  function rectOf(id: string): [number, number, number, number] | null {
    const b = out?.blocks.find((x) => x.id === id);
    return b ? [b.x, b.y, b.w, b.h] : null;
  }
  const shortEdge = $derived(Math.max(1, Math.min(photo.w || width, photo.h || height)));

  /** 倍率を変える（見えている中央の写真の点を保つ。決め120）。 */
  function zoomTo(z: number) {
    if (z === zoom) return;
    origin = zoomOrigin(origin, { w: width, h: height }, photo, zoom, z);
    zoom = z;
  }
  /** 表示を動かし始める（スペースを押しながらのドラッグ）。 */
  function startPan(e: PointerEvent) {
    if (panStart) return;
    panStart = { x: e.clientX, y: e.clientY, o: [origin[0], origin[1]] };
    el?.setPointerCapture(e.pointerId);
  }
  /** 「表示を動かす」のボタン（第4章 9.2。ドラッグしない道で、鍵でも押せる。WCAG 2.5.7・2.1.1。決め189）。
   *  動かせない向き（写真の端、全体を表示）は押せない。読むだけでも押せる（表示の操作）。 */
  const VIEW_DIRS = ['left', 'up', 'down', 'right'] as const;
  type ViewDir = (typeof VIEW_DIRS)[number];
  const viewLabelId = $props.id();
  const viewNext = $derived(
    Object.fromEntries(
      VIEW_DIRS.map((d) => [d, stepOrigin(origin, d, { w: width, h: height }, photo, zoom)]),
    ) as Record<ViewDir, [number, number]>,
  );
  function canMove(d: ViewDir): boolean {
    const n = viewNext[d];
    return n[0] !== origin[0] || n[1] !== origin[1];
  }
  function moveView(d: ViewDir) {
    if (canMove(d)) origin = viewNext[d];
  }
  /** 動かした後の原点（写真の外へ出ない整数）。 */
  function panOrigin(p: { x: number; y: number; o: [number, number] }, e: PointerEvent): [number, number] {
    const z = Math.max(1e-6, zoom);
    return clampOrigin(
      [p.o[0] - (e.clientX - p.x) / z, p.o[1] - (e.clientY - p.y) / z],
      { w: width, h: height },
      photo,
      zoom,
    );
  }

  /** 揃えの層が同じまとまりにあればそのまとまり（まとまりをまたぐ揃えは写真の縦横で崩れる。UF22）。 */
  /** 選んだ層の枠（決め56。親の層の一覧で選んだ層も同じ所に示す）。枠の中の矩形を画面へ回して置く。 */
  const layerMarks = $derived.by(() => {
    if (selected.length !== 1) return [];
    const pb = out?.blocks.find((b) => b.id === selected[0]);
    if (!pb) return [];
    const ids = new Set([...layerSel, ...(selectedLayer ? [selectedLayer] : [])]);
    return pb.layers
      .filter((l) => ids.has(l.id))
      .map((l) => {
        const c = fromFrame({ x: l.x + l.w / 2, y: l.y + l.h / 2 }, pb.frame, pb.rotation);
        return {
          id: l.id,
          x: c.x - l.w / 2,
          y: c.y - l.h / 2,
          w: l.w,
          h: l.h,
          deg: pb.rotation + l.rotation,
        };
      });
  });
  const alignBlock = $derived.by(() => {
    if (layerSel.length < 2 || selected.length !== 1) return null;
    const pb = out?.blocks.find((x) => x.id === selected[0]);
    if (!pb) return null;
    return layerSel.every((id) => pb.layers.some((l) => l.id === id)) ? pb : null;
  });
  /** 同じまとまりの層の揃え・等しい間隔（第4章 9.1。決め39）：ずらしの差 ＝ 画面の画素の差 ÷（写真の短辺 × 倍率 ×
   *  まとまりの大きさ）。1段で送る。 */
  async function alignLayers(kind: AlignKind | 'dist-h' | 'dist-v') {
    const pb = alignBlock;
    const b = pb ? blockOf(pb.id) : undefined;
    if (!pb || !b) return;
    const rects = pb.layers
      .filter((l) => layerSel.includes(l.id))
      .map((l) => ({ id: l.id, x: l.x, y: l.y, w: l.w, h: l.h }));
    const next =
      kind === 'dist-h'
        ? distribute(rects, 'h')
        : kind === 'dist-v'
          ? distribute(rects, 'v')
          : align(rects, kind);
    const k = 1 / Math.max(1e-6, shortEdge * zoom * (b.scale ?? 1));
    const ops: EditOp[] = [];
    next.forEach((r, i) => {
      const old = rects[i]!;
      const layer = b.layers.find((l) => l.id === r.id);
      if (!layer || (r.x === old.x && r.y === old.y)) return;
      ops.push({
        kind: 'set_layer_offset',
        layer: r.id,
        offset: [layer.offset[0] + (r.x - old.x) * k, layer.offset[1] + (r.y - old.y) * k],
      });
    });
    await send(ops);
  }
  /** 画面の上の点（枠の座標）。 */
  function local(e: MouseEvent): { x: number; y: number } {
    const r = el?.getBoundingClientRect();
    return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
  }
  /** 枠の点を `.stage` の中の点（まとまりの枠と同じ座標）に。 */
  function onStage(p: { x: number; y: number }): { x: number; y: number } {
    return { x: (p.x - stageT.x) / stageK, y: (p.y - stageT.y) / stageK };
  }
  function previewOf(id: string): PreviewBlock | undefined {
    return out?.blocks.find((x) => x.id === id);
  }
  /** 押した点の層（まとまりの枠の中の座標で、層の角度も逆に回して見る。決め56）。 */
  function layerAt(id: string, p: { x: number; y: number }): string | null {
    const pb = previewOf(id);
    if (!pb || pb.layers.length === 0) return null;
    const q = toFrame(p, pb.frame, pb.rotation);
    // 固定した層は写真の上で選べない（層の一覧からは選べる。第4章 4.2 の表の「固定」。決め122）
    const locked = new Set((blockOf(id)?.layers ?? []).filter((l) => l.locked).map((l) => l.id));
    for (const l of pb.layers) if (!locked.has(l.id) && hitRotated(q, l, l.rotation)) return l.id;
    return null;
  }
  async function pickAt(e: MouseEvent) {
    // 中心は「点 ÷ 倍率 ＋ 原点」で原本の画素にするので、真ん中に置くずらしと動かす途中のずらしを引いて送る
    const p = local(e);
    const x = p.x - shift.x - pan.dx;
    const y = p.y - shift.y - pan.dy;
    const done = picking;
    if (!done) return;
    try {
      done(await commands.pick_color(target, { width, height, scale: zoom, origin }, null, x, y));
    } catch {
      done(null);
    }
  }

  function pointerDown(e: PointerEvent, id: string, kind: 'move' | 'scale' | 'rotate') {
    // スペースを押している間はまとまりの上でも表示を動かす
    if (spaceHeld) {
      startPan(e);
      return;
    }
    // 写真から拾う間は選ばず動かさない（拾うのは画布の根の click。決め190）
    if (picking) return;
    const b = blockOf(id);
    if (!b) return;
    const additive = e.shiftKey;
    if (kind === 'move') {
      // 選んだまとまりをもう1度押すと押した所の層を選ぶ（Shift で揃えの選びに足す）
      const again = selected.includes(id) && selected.length === 1;
      const hit = again ? layerAt(id, onStage(local(e))) : null;
      if (hit) {
        if (additive)
          layerSel = layerSel.includes(hit) ? layerSel.filter((x) => x !== hit) : [...layerSel, hit];
        else layerSel = [hit];
        selectedLayer = hit;
      } else if (additive) {
        selected = selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id];
        layerSel = [];
      } else if (!selected.includes(id)) {
        selected = [id];
        layerSel = [];
      }
    }
    if (readonly) return;
    const r = rectOf(id);
    if (!r) return;
    drag = { kind, id, startX: e.clientX, startY: e.clientY, rect: r, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  /** 動かす間の寄せ（第4章 9.1）：選んだまとまりの枠の左・中央・右（上・中央・下）を、写真の辺・中央線・他の
   *  まとまりの枠の辺に、写真の短辺の0.5% の距離で当てる。戻りは寄せた後の画面の画素のずらしと線。 */
  function snapMove(rawDx: number, rawDy: number, alt: boolean) {
    const moving = selected.map((id) => previewOf(id)?.frame).filter((f) => f !== undefined);
    const others = (out?.blocks ?? []).filter((b) => !selected.includes(b.id)).map((b) => b.frame);
    // 写真の辺は、まとまりの枠と同じく描いた時の見え方の座標
    const z = shown.z;
    const px0 = -shown.o[0] * z;
    const py0 = -shown.o[1] * z;
    const cx = [
      px0,
      px0 + (photo.w * z) / 2,
      px0 + photo.w * z,
      ...others.flatMap((f) => [f.x, f.x + f.w / 2, f.x + f.w]),
    ];
    const cy = [
      py0,
      py0 + (photo.h * z) / 2,
      py0 + photo.h * z,
      ...others.flatMap((f) => [f.y, f.y + f.h / 2, f.y + f.h]),
    ];
    const dist = snapDistancePx(Math.min(photo.w, photo.h) * z);
    let sx: { delta: number; line: number | null } = { delta: 0, line: null };
    let sy: { delta: number; line: number | null } = { delta: 0, line: null };
    for (const f of moving) {
      const a = snapEdges(f.x + rawDx, f.w, cx, dist, alt);
      if (a.line !== null && (sx.line === null || Math.abs(a.delta) < Math.abs(sx.delta))) sx = a;
      const b = snapEdges(f.y + rawDy, f.h, cy, dist, alt);
      if (b.line !== null && (sy.line === null || Math.abs(b.delta) < Math.abs(sy.delta))) sy = b;
    }
    return { dx: rawDx + sx.delta, dy: rawDy + sy.delta, lineX: sx.line, lineY: sy.line };
  }
  function pointerMove(e: PointerEvent) {
    if (panStart) {
      const o = panOrigin(panStart, e);
      pan = { dx: (panStart.o[0] - o[0]) * zoom, dy: (panStart.o[1] - o[1]) * zoom };
      return;
    }
    if (!drag) return;
    drag.moved = true;
    if (drag.kind === 'move') {
      const s = snapMove(e.clientX - drag.startX, e.clientY - drag.startY, e.altKey);
      dragDelta = { dx: s.dx, dy: s.dy };
      guides = { x: s.lineX, y: s.lineY };
    }
  }
  /** まとまりの余白を画面の画素のずらしで動かす操作（基準点の向きで符号。余白は写真の短辺に対する割合）。 */
  function moveOp(b: Block, dxPx: number, dyPx: number): EditOp {
    const sx = b.anchor.includes('right') ? -1 : b.anchor.includes('left') ? 1 : 0;
    const sy = b.anchor.includes('bottom') ? -1 : b.anchor.includes('top') ? 1 : 0;
    const k = 1 / Math.max(1e-6, zoom) / shortEdge;
    return {
      kind: 'set_block_position',
      block: b.id,
      anchor: b.anchor,
      inset: [(b.inset[0] ?? 0) + sx * dxPx * k, (b.inset[1] ?? 0) + sy * dyPx * k],
    };
  }
  async function pointerUp(e: PointerEvent) {
    if (panStart) {
      // 離した時に原点を決めて求め直す（新しい答えが来るまでは、動かした所に前の絵を見せる）
      const o = panOrigin(panStart, e);
      panStart = null;
      pan = { dx: 0, dy: 0 };
      if (o[0] !== origin[0] || o[1] !== origin[1]) origin = o;
      return;
    }
    if (!drag) return;
    const d = drag;
    drag = null;
    guides = { x: null, y: null };
    const delta = dragDelta;
    dragDelta = null;
    if (!d.moved) return;
    const b = blockOf(d.id);
    if (!b) return;
    const [x, y, w, h] = d.rect;
    const dx = (e.clientX - d.startX) / Math.max(1e-6, zoom);
    const dy = (e.clientY - d.startY) / Math.max(1e-6, zoom);
    if (d.kind === 'move') {
      // 選んだ全部を寄せた位置へ、1段で（決め50・51）。基準点はそのまま（第4章 7.1）。
      const s = delta ?? snapMove(e.clientX - d.startX, e.clientY - d.startY, e.altKey);
      const ops = selected
        .map((id) => blockOf(id))
        .filter((x): x is Block => x !== undefined)
        .map((blk) => moveOp(blk, s.dx, s.dy));
      await send(ops);
    } else if (d.kind === 'scale') {
      const origin = { x: x, y: y };
      const s = scaleFromHandle(
        origin,
        { x: x + w, y: y + h },
        { x: x + w + dx * zoom, y: y + h + dy * zoom },
      );
      await onchange({ kind: 'set_block_scale', block: b.id, scale: Math.max(0.05, (b.scale ?? 1) * s) });
    } else {
      const center = { x: x + w / 2, y: y + h / 2 };
      const deg = angleFromHandle(center, { x: x + w / 2 + dx * zoom, y: y - 24 + dy * zoom });
      await onchange({ kind: 'set_block_rotation', block: b.id, rotation: snapRotation(deg, e.shiftKey) });
    }
    refresh();
  }

  async function keydown(e: KeyboardEvent) {
    if (isTyping(e.target)) return;
    if (e.code === 'Space' || e.key === ' ') {
      // ボタンの上のスペースはボタンを押す
      if (e.target instanceof HTMLButtonElement) return;
      e.preventDefault();
      spaceHeld = true;
      return;
    }
    const a = actionFor(e, platform);
    if (!a) return;
    if (a === 'compare') {
      compare = true;
      e.preventDefault();
      return;
    }
    if (a.startsWith('nudge_')) {
      e.preventDefault();
      // 選んだ全部を1回で送る（中心が続けた動かすの組を1段に畳む。第4章 10.2。決め50）
      const ops: EditOp[] = [];
      for (const id of selected) {
        const b = blockOf(id);
        if (!b) continue;
        const dir = a === 'nudge_left' || a === 'nudge_up' ? -1 : 1;
        const inset: [number, number] =
          a === 'nudge_left' || a === 'nudge_right'
            ? [
                nudge(b.inset[0] ?? 0, (b.anchor.includes('right') ? -dir : dir) as 1 | -1, e.shiftKey),
                b.inset[1] ?? 0,
              ]
            : [
                b.inset[0] ?? 0,
                nudge(b.inset[1] ?? 0, (b.anchor.includes('bottom') ? -dir : dir) as 1 | -1, e.shiftKey),
              ];
        ops.push({ kind: 'set_block_position', block: b.id, anchor: b.anchor, inset });
      }
      await send(ops);
      refresh();
      return;
    }
    if (a === 'zoom_in' || a === 'zoom_out') {
      e.preventDefault();
      zoomTo(nextZoom(zoom, a === 'zoom_in' ? 1 : -1));
      return;
    }
    if (a === 'zoom_fit') {
      e.preventDefault();
      zoomTo(fitZoom({ w: width, h: height }, photo));
      return;
    }
    if (a === 'zoom_actual') {
      e.preventDefault();
      zoomTo(1);
      return;
    }
    if (a === 'deselect') {
      selected = [];
      return;
    }
    if (a === 'select_all') {
      e.preventDefault();
      selected = (template?.blocks ?? []).map((b) => b.id);
      return;
    }
    e.preventDefault();
    onaction?.(a);
  }
  function keyup(e: KeyboardEvent) {
    if (e.key === '\\' || e.key === '¥') compare = false;
    if (e.code === 'Space' || e.key === ' ') spaceHeld = false;
  }
  function wheel(e: WheelEvent) {
    if (!(platform === 'mac' ? e.metaKey : e.ctrlKey)) return;
    e.preventDefault();
    zoomTo(nextZoom(zoom, e.deltaY < 0 ? 1 : -1));
  }
</script>

<!-- 画布と、その下の「表示を動かす」の列（決め189）。高さは親に従い、画布の最小の高さは CSS の変数で親が決める -->
<div class="frame">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
  <div
    class="canvas"
    bind:this={el}
    data-work
    tabindex="0"
    role="application"
    aria-label={t('g25.canvas')}
    onkeydown={keydown}
    onkeyup={keyup}
    onwheel={wheel}
    onpointermove={pointerMove}
    onpointerup={pointerUp}
    onpointerdown={(e) => {
      pressPanned = spaceHeld;
      if (spaceHeld) startPan(e);
    }}
    onclick={(e) => {
      // 写真から拾う色は離した時に取る（click は押した所と離した所の共通の祖先に届くので、画布の外で離すと届かず
      // 中止になる。WCAG 2.5.2。決め190）。表示を動かした押しの click では取らない
      if (picking && !pressPanned) void pickAt(e);
    }}
    class:picking={pickArmed}
    class:panning={spaceHeld}
  >
    {#if pickArmed}<p class="hint" use:announce>{t('g25.pick_hint')}</p>{/if}
    <!-- 写真・切り出し・まとまり・層の印は、答えを描いた時の見え方の座標で置き、今の見え方へ動かす（決め120） -->
    <div class="stage" style={`transform:translate(${stageT.x}px,${stageT.y}px) scale(${stageK})`}>
      {#if out?.photo_preview}
        <img
          class="photo"
          src={fileSrc(out.photo_preview)}
          alt={t('g25.preview_alt')}
          draggable="false"
          style={`left:${-shown.o[0] * shown.z}px;top:${-shown.o[1] * shown.z}px;width:${photo.w * shown.z}px;height:${photo.h * shown.z}px`}
        />
      {/if}
      <!-- 縮小の画像の倍率を超えた拡大の原寸の切り出し（第4章 9.4。倍率1未満は画面の画素へ縮めて来る） -->
      {#if out?.region}
        <!-- 道が変われば作り直す（読み込みの間、前の切り出しを新しい見え方の所に出さない） -->
        {#key out.region}
          <img
            class="region"
            class:pixelated={shown.z > 1}
            src={fileSrc(out.region)}
            alt=""
            draggable="false"
            style={`transform:scale(${Math.max(1, shown.z)})`}
          />
        {/key}
      {/if}
      {#if out && !compare}
        {#each out.blocks as blk (blk.id)}
          {@const id = blk.id}
          {@const [x, y, w, h] = [blk.x, blk.y, blk.w, blk.h]}
          {@const sel = selected.includes(id)}
          {@const locked = blockOf(id)?.layers.every((l) => l.locked) ?? false}
          <div
            class="block"
            class:sel
            class:locked
            style={`left:${x}px;top:${y}px;width:${w}px;height:${h}px${sel && dragDelta ? `;transform:translate(${dragDelta.dx}px,${dragDelta.dy}px)` : ''}`}
            role="button"
            tabindex="-1"
            aria-label={blockOf(id)?.name ?? id}
            aria-pressed={sel}
            data-target-exception="essential"
            onpointerdown={(e) => !locked && pointerDown(e, id, 'move')}
          >
            <img class="render" src={fileSrc(blk.path)} alt="" draggable="false" />
            {#if sel && !locked}
              <div
                class="handle rotate"
                role="slider"
                aria-label={t('g25.rotate_handle')}
                aria-valuenow={blockOf(id)?.rotation ?? 0}
                tabindex="-1"
                onpointerdown={(e) => {
                  e.stopPropagation();
                  pointerDown(e, id, 'rotate');
                }}
              ></div>
              <div
                class="handle corner"
                role="slider"
                aria-label={t('g25.scale_handle')}
                aria-valuenow={blockOf(id)?.scale ?? 1}
                tabindex="-1"
                onpointerdown={(e) => {
                  e.stopPropagation();
                  pointerDown(e, id, 'scale');
                }}
              ></div>
            {/if}
          </div>
        {/each}
        {#each layerMarks as m (m.id)}<div
            class="layer-sel"
            data-testid="g25-layer-mark"
            aria-hidden="true"
            style={`left:${m.x}px;top:${m.y}px;width:${m.w}px;height:${m.h}px;transform:${dragDelta ? `translate(${dragDelta.dx}px,${dragDelta.dy}px) ` : ''}rotate(${m.deg}deg)`}
          ></div>{/each}
      {/if}
    </div>
    {#if out && !compare}
      <!-- 寄せの線は枠の端から端まで（.stage の座標を枠の座標へ） -->
      {#if guides.x !== null}<div class="guide v" style={`left:${stageT.x + stageK * guides.x}px`}></div>{/if}
      {#if guides.y !== null}<div class="guide h" style={`top:${stageT.y + stageK * guides.y}px`}></div>{/if}
      <!-- 配置の知らせ（決め85）：種類の文言と足りない字。同じまとまりに同じ種類が並び得るので番号を鍵にする -->
      {#each out.issues as i, n (n)}<span class="issue"
          >{t(`layout_issue.${i.kind}`, { chars: i.chars.join(' ') })}</span
        >{/each}
      {#if layerSel.length >= 2}
        <div class="aligner" role="toolbar" aria-label={t('g25.align_layers')}>
          {#if alignBlock}
            {#each ['left', 'h-center', 'right', 'top', 'v-center', 'bottom'] as k (k)}<button
                data-testid={`g25-align-${k}`}
                disabled={readonly}
                onclick={() => alignLayers(k as AlignKind)}>{t(`align_layers.${k}`)}</button
              >{/each}
            <button
              data-testid="g25-dist-h"
              disabled={readonly || layerSel.length < 3}
              onclick={() => alignLayers('dist-h')}>{t('align_layers.dist_h')}</button
            >
            <button
              data-testid="g25-dist-v"
              disabled={readonly || layerSel.length < 3}
              onclick={() => alignLayers('dist-v')}>{t('align_layers.dist_v')}</button
            >
          {:else}
            <span class="note">{t('g25.align_one_block')}</span>
          {/if}
        </div>
      {/if}
    {/if}
    <div class="zoom" use:announce>
      {Math.round(zoom * 100)}%{compare ? ` ${sep()} ${t('g25.comparing')}` : ''}
    </div>
  </div>
  <div class="view" role="group" aria-labelledby={viewLabelId} data-testid="canvas-view">
    <span id={viewLabelId}>{t('g25.view_move')}</span>
    <Button
      testid="canvas-view-left"
      ariaLabel={t('g25.view_left')}
      disabled={!canMove('left')}
      onclick={() => moveView('left')}><Icon name="left" /></Button
    >
    <Button
      testid="canvas-view-up"
      ariaLabel={t('g25.view_up')}
      disabled={!canMove('up')}
      onclick={() => moveView('up')}><Icon name="up" /></Button
    >
    <Button
      testid="canvas-view-down"
      ariaLabel={t('g25.view_down')}
      disabled={!canMove('down')}
      onclick={() => moveView('down')}><Icon name="down" /></Button
    >
    <Button
      testid="canvas-view-right"
      ariaLabel={t('g25.view_right')}
      disabled={!canMove('right')}
      onclick={() => moveView('right')}><Icon name="right" /></Button
    >
  </div>
</div>

<style>
  /* 親の高さに従う縦の並び。画布の最小の高さは親が CSS の変数で決める（既定 480px。G-09 の拡大は 0。決め189） */
  .frame {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: 100%;
    height: 100%;
  }
  .view {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1);
  }
  .canvas {
    position: relative;
    flex: 1 1 auto;
    width: 100%;
    min-height: var(--canvas-min-height, 480px);
    overflow: hidden;
    border-radius: var(--radius);
    touch-action: none;
    user-select: none;
  }
  .stage {
    position: absolute;
    left: 0;
    top: 0;
    width: 100%;
    height: 100%;
    transform-origin: 0 0;
  }
  /* 写真は原本×倍率の大きさで、左上を「−原点×倍率」に置く（第4章 9.3 の表の「等倍」。決め120） */
  .photo {
    position: absolute;
    max-width: none;
    pointer-events: none;
  }
  .region {
    position: absolute;
    left: 0;
    top: 0;
    max-width: none;
    transform-origin: 0 0;
    pointer-events: none;
  }
  .region.pixelated {
    image-rendering: pixelated;
  }
  .render {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .canvas.panning,
  .canvas.panning .block {
    cursor: grab;
  }
  .block {
    position: absolute;
    /* 白の破線の外に黒の1画素（work-focus の2色）。どの写真の上でもどちらかが 3:1 以上で見える（1.4.11） */
    border: 1px dashed var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
    cursor: move;
  }
  .block.sel {
    border: 2px solid var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
  }
  .block.locked {
    cursor: not-allowed;
    border-style: dotted;
  }
  .handle {
    position: absolute;
    width: 44px;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .handle::after {
    content: '';
    width: 14px;
    height: 14px;
    background: var(--c-focus-inner);
    border: 2px solid var(--c-focus-outer);
    border-radius: 50%;
  }
  .corner {
    right: -22px;
    bottom: -22px;
    cursor: nwse-resize;
  }
  .rotate {
    left: calc(50% - 22px);
    top: -46px;
    cursor: grab;
  }
  /* 寄せの線：白の1画素の両側に黒の1画素（work-focus の2色。決め227） */
  .guide {
    position: absolute;
    background: var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
    pointer-events: none;
  }
  .guide.v {
    top: 0;
    bottom: 0;
    width: 1px;
  }
  .guide.h {
    left: 0;
    right: 0;
    height: 1px;
  }
  .issue {
    position: absolute;
    left: 8px;
    bottom: 8px;
    background: var(--c-warn);
    color: var(--c-on-warn);
    padding: 0 var(--sp-2);
    border-radius: 4px;
  }
  .canvas.picking {
    cursor: crosshair;
  }
  .hint {
    position: absolute;
    left: 8px;
    top: 8px;
    margin: 0;
    padding: var(--sp-1) var(--sp-2);
    background: var(--c-surface);
    /* 面の上の字（灰色の地の白を受け継がない。決め224） */
    color: var(--c-text);
    border-radius: var(--radius-sm);
    z-index: 3;
  }
  /* 選んだ層の印：白の2画素の破線の外に黒の1画素（work-focus の2色。どの写真と灰色の地の上でもどちらかが 3:1 以上。
     1色の accent は明るい表示の灰色の地に 1.05。決め227）。塊の枠（1画素の破線）・選んだ塊（実線）とは線の形で分かれる */
  .layer-sel {
    position: absolute;
    border: 2px dashed var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
    pointer-events: none;
    z-index: 2;
  }
  .aligner {
    position: absolute;
    left: 8px;
    bottom: 8px;
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    padding: var(--sp-1);
    background: var(--c-surface);
    border-radius: var(--radius-sm);
    z-index: 3;
  }
  .aligner button {
    min-height: var(--target);
    min-width: var(--target);
  }
  .zoom {
    position: absolute;
    right: 8px;
    bottom: 8px;
    color: var(--c-work-text);
    font-size: var(--fs-note);
  }
</style>
