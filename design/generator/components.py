"""Shared libadwaita-style components for the Burrow mockups.

Every board is a self-contained .dc.html file; this module builds them from
one stylesheet (light/dark tokens) and shared HTML snippets.
"""

FONTS = ('<link rel="preconnect" href="https://fonts.googleapis.com">\n'
         '<link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700;800&amp;'
         'family=JetBrains+Mono:wght@400;500&amp;display=swap" rel="stylesheet">')

CSS = r"""
body{margin:0}
.t-light{--win:#fafafb;--view:#ffffff;--head:#ffffff;--side:#ebebed;--fg:#2e2e32;--dim:#62626a;--faint:#8b8b91;--border:rgba(0,0,6,.09);--hover:rgba(0,0,6,.06);--sel:rgba(0,0,6,.1);--accent:#3584e4;--accent-text:#0461be;--pop:#ffffff;--dialog:#fafafb;--card:#ffffff;--shadow:0 1px 3px rgba(0,0,6,.12),0 8px 28px rgba(0,0,6,.16);--btn:rgba(0,0,6,.08);--code:#f0f0f2;--pill:rgba(0,0,6,.07);--tag-bg:rgba(53,132,228,.14);--tag-fg:#0457ad;--hl:rgba(248,228,92,.6);--syn:#77767b;--mark:rgba(53,132,228,.16);--hit:rgba(248,228,92,.75);--chip:rgba(0,0,6,.07);--c-note-bg:#e6effb;--c-note-fg:#0457ad;--c-tip-bg:#e0f5e9;--c-tip-fg:#1b6b42;--c-warn-bg:#fdf3d8;--c-warn-fg:#7a4d00;--c-danger-bg:#fce8e8;--c-danger-fg:#a51d2d;--quote-bg:#f4f4f5;--backdrop:rgba(0,0,6,.28);--destructive:#c01c28;--destructive-bg:#e01b24;--banner:#dbe8fa;--toast:#36363a;--entry:rgba(0,0,6,.06);--frame:#d6d6da;--img-bg:#f4f4f5;--sel-text:rgba(53,132,228,.25);color-scheme:light}
.t-dark{--win:#222226;--view:#1d1d20;--head:#2e2e32;--side:#2e2e32;--fg:#ffffff;--dim:#a2a2a8;--faint:#7c7c82;--border:rgba(255,255,255,.1);--hover:rgba(255,255,255,.07);--sel:rgba(255,255,255,.1);--accent:#3584e4;--accent-text:#81d0ff;--pop:#36363a;--dialog:#36363a;--card:rgba(255,255,255,.08);--shadow:0 1px 3px rgba(0,0,0,.35),0 8px 28px rgba(0,0,0,.45);--btn:rgba(255,255,255,.1);--code:rgba(255,255,255,.06);--pill:rgba(255,255,255,.1);--tag-bg:rgba(53,132,228,.3);--tag-fg:#a8cdf5;--hl:rgba(246,211,45,.32);--syn:#9a9aa0;--mark:rgba(53,132,228,.38);--hit:rgba(246,211,45,.45);--chip:rgba(255,255,255,.1);--c-note-bg:rgba(53,132,228,.17);--c-note-fg:#a8cdf5;--c-tip-bg:rgba(46,194,126,.15);--c-tip-fg:#8ff0a4;--c-warn-bg:rgba(229,165,10,.15);--c-warn-fg:#f8e45c;--c-danger-bg:rgba(224,27,36,.18);--c-danger-fg:#ff8a80;--quote-bg:rgba(255,255,255,.05);--backdrop:rgba(0,0,0,.5);--destructive:#ff7b63;--destructive-bg:#c01c28;--banner:rgba(53,132,228,.25);--toast:#4a4a50;--entry:rgba(255,255,255,.08);--frame:#0f0f11;--img-bg:#2a2a2e;--sel-text:rgba(53,132,228,.45);color-scheme:dark}
.win{position:relative;box-sizing:border-box;display:flex;overflow:hidden;font-family:Inter,sans-serif;color:var(--fg);background:var(--view);border-radius:12px;border:1px solid var(--frame);font-size:15px}
.col{display:flex;flex-direction:column;min-width:0}
.side{background:var(--side);display:flex;flex-direction:column;flex-shrink:0;border-right:1px solid var(--border)}
.hb{height:47px;flex-shrink:0;display:flex;align-items:center;gap:4px;padding:0 7px;box-sizing:border-box;background:var(--head)}
.side .hb{background:transparent}
.ib{width:34px;height:34px;border:0;border-radius:8px;background:transparent;color:var(--fg);display:inline-flex;align-items:center;justify-content:center;padding:0;flex-shrink:0}
.ib:hover,.ib.on{background:var(--sel)}
.close{width:24px;height:24px;border-radius:50%;background:var(--btn);border:0;color:var(--fg);display:inline-flex;align-items:center;justify-content:center;margin:0 5px;padding:0;flex-shrink:0}
.vault{flex:1;height:34px;border:0;border-radius:8px;background:transparent;font:600 15px Inter,sans-serif;color:var(--fg);display:inline-flex;align-items:center;justify-content:center;gap:6px;min-width:0}
.vault.on,.vault:hover{background:var(--sel)}
.pillbtn{height:34px;border:0;border-radius:8px;background:transparent;color:var(--fg);display:inline-flex;align-items:center;gap:6px;padding:0 10px;font:600 14px Inter,sans-serif}
.pillbtn.on,.pillbtn:hover{background:var(--sel)}
.anch{position:relative;display:inline-flex}
.list{display:flex;flex-direction:column;gap:2px;padding:4px 8px}
.row{height:36px;border:0;border-radius:6px;background:transparent;display:flex;align-items:center;gap:8px;padding:0 8px;font:400 14.5px Inter,sans-serif;color:var(--fg);text-align:left;width:100%;box-sizing:border-box;white-space:nowrap}
.row:hover{background:var(--hover)}
.row.sel{background:var(--sel);font-weight:600}
.row.ctx{box-shadow:inset 0 0 0 2px var(--accent)}
.row .n{margin-left:auto;color:var(--dim);font-size:13px;font-weight:400}
.ind{padding-left:52px}.root{padding-left:30px}
.sect{font-size:13px;font-weight:700;color:var(--dim);padding:14px 16px 4px}
.dim{color:var(--dim)}.faint{color:var(--faint)}
.md{line-height:1.6;font-size:16px}
.md p{margin:0 0 14px}
.ttl{font-size:30px;font-weight:800;line-height:1.25;margin:0 0 10px;letter-spacing:-.01em}
.ttl.auto{color:var(--faint)}
.md h1{font-size:27px;font-weight:800;margin:22px 0 8px;line-height:1.3}
.md h2{font-size:21px;font-weight:700;margin:26px 0 8px;line-height:1.3}
.md h3{font-size:18px;font-weight:700;margin:20px 0 6px;line-height:1.3}
.wl{color:var(--accent-text);text-decoration:none;font-weight:500}
.wl.unres{opacity:.62;text-decoration:underline dashed;text-underline-offset:3px;text-decoration-thickness:1px}
.lk{color:var(--accent-text);text-decoration:underline;text-underline-offset:2px}
.tag{display:inline-block;background:var(--tag-bg);color:var(--tag-fg);border-radius:99px;padding:0 8px;font-size:14px;font-weight:500;line-height:23px}
.ic{font-family:'JetBrains Mono',monospace;font-size:14px;background:var(--pill);border-radius:5px;padding:1px 5px}
.hlt{background:var(--hl);border-radius:3px;padding:0 1px}
.strike{text-decoration:line-through;color:var(--dim)}
.hit{background:var(--hit);border-radius:3px;padding:0 1px;color:inherit}
.syn{color:var(--syn);font-family:'JetBrains Mono',monospace;font-size:14px;font-weight:400;font-style:normal}
.caret{display:inline-block;width:2px;height:20px;background:var(--accent);vertical-align:-4px;margin:0 -1px}
.callout{border-radius:10px;padding:12px 16px;margin:0 0 14px}
.callout .ch{display:flex;align-items:center;gap:8px;font-weight:700;margin-bottom:2px}
.callout p{margin:0}
.callout.note{background:var(--c-note-bg)}.callout.note .ch{color:var(--c-note-fg)}
.callout.tip{background:var(--c-tip-bg)}.callout.tip .ch{color:var(--c-tip-fg)}
.callout.warn{background:var(--c-warn-bg)}.callout.warn .ch{color:var(--c-warn-fg)}
.callout.danger{background:var(--c-danger-bg)}.callout.danger .ch{color:var(--c-danger-fg)}
.quote{background:var(--quote-bg);border-radius:10px;padding:12px 16px;margin:0 0 14px;color:var(--dim)}
.tasks,.bul,.num{margin:0 0 6px;padding:0;display:flex;flex-direction:column;gap:4px}
.tasks{list-style:none}
.tasks li{display:flex;align-items:center;gap:10px;min-height:30px}
.bul{list-style:none}.bul li{display:flex;gap:10px;min-height:28px;align-items:baseline}
.bul li::before{content:"•";color:var(--dim);width:14px;text-align:center;flex-shrink:0}
.bul .sub{padding-left:28px}.bul .sub li::before{content:"◦"}
.num{list-style:none;counter-reset:n}.num li{display:flex;gap:10px;min-height:28px;counter-increment:n}
.num li::before{content:counter(n) ".";color:var(--dim);width:18px;text-align:right;flex-shrink:0}
.cbw{position:relative;width:20px;height:20px;flex-shrink:0}
.cb{appearance:none;-webkit-appearance:none;margin:0;width:20px;height:20px;border-radius:6px;border:2px solid var(--faint);box-sizing:border-box;background:transparent}
.cb:checked{background:var(--accent);border-color:var(--accent)}
.ck{position:absolute;left:3px;top:3px;display:none;pointer-events:none}
.cb:checked + .ck{display:block}
.done{color:var(--dim)}
.tblw{border:1px solid var(--border);border-radius:10px;overflow:hidden;margin:0 0 6px}
table{border-collapse:collapse;width:100%;font-size:15px}
th{background:var(--code);text-align:left;font-weight:600;padding:8px 14px;border-bottom:1px solid var(--border)}
td{padding:8px 14px;border-bottom:1px solid var(--border)}
tr:last-child td{border-bottom:0}
.mono{font-family:'JetBrains Mono',monospace;font-size:14px}
.code{position:relative;background:var(--code);border-radius:10px;padding:14px 16px;margin:0 0 14px;font-family:'JetBrains Mono',monospace;font-size:13.5px;line-height:1.6;white-space:pre-wrap;color:var(--fg)}
.code .lang{position:absolute;right:12px;top:8px;font-family:Inter,sans-serif;font-size:12px;color:var(--dim)}
.k{color:var(--accent-text);font-weight:500}.f{color:#a347ba}
.t-dark .f{color:#dc8add}
.hr{height:1px;background:var(--border);margin:18px 0}
.img{background:var(--img-bg);border-radius:10px;margin:0 0 14px;display:block;max-width:100%;height:auto}
.chip{display:inline-flex;align-items:center;height:26px;padding:0 10px;border-radius:99px;font-size:13.5px;font-weight:500;background:var(--chip);color:var(--fg)}
.props{border-top:1px solid var(--border);border-bottom:1px solid var(--border);padding:6px 0;margin:0 0 20px}
.prop{display:grid;grid-template-columns:140px minmax(0,1fr);align-items:center;min-height:36px;gap:8px}
.pl{display:flex;align-items:center;gap:8px;color:var(--dim);font-size:14px}
.pv{display:flex;flex-wrap:wrap;gap:6px;font-size:14.5px;align-items:center}
.pv .val{padding:4px 8px;margin-left:-8px;border-radius:6px}
.pv .val.on{background:var(--sel)}
.add{border:0;background:transparent;color:var(--dim);font:500 14px Inter,sans-serif;display:inline-flex;align-items:center;gap:6px;height:32px;padding:0 8px;border-radius:6px;margin-left:-8px}
.add.on,.add:hover{background:var(--hover)}
.pop{position:absolute;z-index:5;background:var(--pop);color:var(--fg);border-radius:12px;box-shadow:var(--shadow);padding:6px;box-sizing:border-box;text-align:left;font-weight:400;font-size:14.5px;line-height:1.4}
.pop::before{content:"";position:absolute;top:-6px;left:var(--ax,22px);width:12px;height:12px;background:var(--pop);transform:rotate(45deg);border-radius:2px}
.pop.right::before{left:auto;right:var(--ax,16px)}
.pop.noarrow::before{display:none}
.mi{display:flex;align-items:center;gap:10px;height:34px;padding:0 12px;border-radius:6px;border:0;background:transparent;width:100%;box-sizing:border-box;font:400 14.5px Inter,sans-serif;color:var(--fg);text-align:left;white-space:nowrap}
.mi:hover,.mi.on{background:var(--hover)}
.mi .acc{margin-left:auto;padding-left:24px;flex-shrink:0;color:var(--dim);font-size:13px}
.mi.danger{color:var(--destructive)}
.mi .chk{width:16px;display:inline-flex;margin-left:-4px}
.sep{height:1px;background:var(--border);margin:6px 4px}
.ph{font-size:13px;font-weight:700;color:var(--dim);padding:6px 10px 4px}
.bl{display:block;text-decoration:none;color:var(--fg);border-radius:8px;padding:8px 10px}
.bl:hover{background:var(--hover);color:var(--fg)}
.bl b{display:block;font-size:14.5px;font-weight:600}
.bl span{display:block;font-size:13.5px;color:var(--dim);line-height:1.45}
.bl em{font-style:normal;font-size:12.5px;color:var(--faint)}
mark{background:var(--mark);color:inherit;border-radius:3px;padding:0 2px}
.entry{display:flex;align-items:center;gap:8px;height:36px;border-radius:8px;background:var(--entry);padding:0 10px;color:var(--dim);box-sizing:border-box;font-size:14.5px}
.entry.focus{box-shadow:0 0 0 2px rgba(53,132,228,.55);background:var(--view)}
.t-dark .entry.focus{background:rgba(255,255,255,.04)}
.entry input{border:0;background:transparent;font:400 14.5px Inter,sans-serif;color:var(--fg);outline:0;width:100%;padding:0}
.entry input::placeholder{color:var(--faint)}
.btn{height:34px;border-radius:8px;border:0;padding:0 14px;font:600 14px Inter,sans-serif;background:var(--btn);color:var(--fg);display:inline-flex;align-items:center;justify-content:center;gap:6px;white-space:nowrap}
.btn.sugg{background:var(--accent);color:#ffffff}
.btn.big{border-radius:99px;height:44px;padding:0 28px;min-width:220px;font-size:15px}
.btn.flat{background:transparent}
.btn.destr{color:var(--destructive)}
.btn.destr-fill{background:var(--destructive-bg);color:#ffffff}
.backdrop{position:absolute;inset:0;background:var(--backdrop);z-index:8}
.dialog{position:absolute;z-index:9;background:var(--dialog);color:var(--fg);border-radius:14px;box-shadow:var(--shadow);box-sizing:border-box;overflow:hidden}
.kbd{display:inline-flex;align-items:center;height:20px;padding:0 6px;border-radius:5px;background:var(--btn);font-size:12px;font-weight:600;color:var(--dim)}
.toast{position:absolute;left:50%;transform:translateX(-50%);bottom:24px;z-index:6;background:var(--toast);color:#ffffff;border-radius:99px;display:flex;align-items:center;gap:10px;padding:6px 6px 6px 20px;font-size:14.5px;box-shadow:var(--shadow);white-space:nowrap}
.toast .tb{background:rgba(255,255,255,.15);color:#ffffff;border:0;border-radius:99px;height:32px;padding:0 14px;font:600 14px Inter,sans-serif}
.toast .tx{width:32px;height:32px;border-radius:50%;border:0;background:transparent;color:#ffffff;display:inline-flex;align-items:center;justify-content:center}
.banner{display:flex;align-items:center;gap:12px;justify-content:center;min-height:48px;padding:6px 12px;background:var(--banner);font-size:14.5px;flex-shrink:0}
.banner.error{background:var(--c-danger-bg);color:var(--c-danger-fg)}
.banner.error .btn.flat{color:var(--c-danger-fg)}
.banner.error .btn.flat:hover{background:rgba(224,27,36,.1)}
.status{display:flex;flex-direction:column;align-items:center;justify-content:center;text-align:center;padding:24px}
.status h2{font-size:24px;font-weight:800;margin:18px 0 8px}
.status p{margin:0 0 22px;color:var(--dim);max-width:360px;line-height:1.5}
.boxed{background:var(--card);border-radius:12px;box-shadow:0 0 0 1px var(--border);overflow:hidden}
.t-light .boxed{box-shadow:0 0 0 1px var(--border),0 1px 2px rgba(0,0,6,.05)}
.arow{display:flex;align-items:center;gap:12px;min-height:54px;padding:8px 14px;border-top:1px solid var(--border);box-sizing:border-box}
.arow:first-child{border-top:0}
.arow .t{flex:1;min-width:0}
.arow .t b{display:block;font-weight:500;font-size:15px}
.arow .t span{display:block;color:var(--dim);font-size:13px;margin-top:1px}
.grp{margin:0 0 24px}
.grp h3{font-size:15px;font-weight:700;margin:0 0 8px 2px}
.sw{width:48px;height:28px;border-radius:99px;background:var(--btn);position:relative;border:0;padding:0;flex-shrink:0}
.sw span{position:absolute;top:3px;left:3px;width:22px;height:22px;border-radius:50%;background:#ffffff;box-shadow:0 1px 3px rgba(0,0,0,.3)}
.sw.on{background:var(--accent)}.sw.on span{left:23px}
.combo{display:inline-flex;align-items:center;gap:8px;color:var(--dim);font-size:14.5px}
.vs{display:flex;gap:4px;justify-content:center}
.vs button{border:0;background:transparent;color:var(--fg);font:600 14px Inter,sans-serif;height:34px;padding:0 14px;border-radius:8px;display:inline-flex;align-items:center;gap:8px}
.vs button.on{background:var(--sel)}
.sheet{position:absolute;left:0;right:0;bottom:0;z-index:9;background:var(--dialog);border-radius:14px 14px 0 0;box-shadow:var(--shadow)}
.sheet .handle{width:36px;height:4px;border-radius:99px;background:var(--faint);opacity:.6;margin:8px auto 4px}
.res{display:block;text-decoration:none;color:var(--fg);border-radius:8px;padding:8px 10px}
.res.sel{background:var(--sel)}
.res b{display:block;font-size:14.5px;font-weight:600}
.res span{display:block;font-size:13.5px;color:var(--dim);line-height:1.45;margin-top:2px}
.res .m{display:inline;font-size:inherit;margin:0;color:var(--accent-text);line-height:inherit}
.md .p{margin:0 0 14px}
.cal{width:100%;border-collapse:collapse;font-size:14px}
.cal th{background:transparent;border:0;font-size:12px;color:var(--dim);font-weight:600;padding:6px 0;text-align:center}
.cal td{border:0;padding:2px;text-align:center}
.cal td span{display:inline-flex;width:32px;height:32px;align-items:center;justify-content:center;border-radius:50%}
.cal td.o span{color:var(--faint)}
.cal td.today span{box-shadow:inset 0 0 0 1.5px var(--accent)}
.cal td.pick span{background:var(--accent);color:#ffffff;font-weight:700}
.lbl{font-size:12px;font-weight:700;letter-spacing:.04em;text-transform:uppercase;color:var(--faint)}
"""

ICONS = {
    "sidebar": '<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2"></rect><path d="M6 3v10"></path>',
    "search": '<circle cx="7" cy="7" r="4.5"></circle><path d="M10.5 10.5l3.5 3.5"></path>',
    "newnote": '<path d="M8 2.75H4.75a2 2 0 0 0-2 2v6.5a2 2 0 0 0 2 2h6.5a2 2 0 0 0 2-2V8"></path><path d="M11.5 2.5l2 2-5.5 5.5H6V8z"></path>',
    "menu": '<path d="M2.5 4h11M2.5 8h11M2.5 12h11"></path>',
    "close": '<path d="M4 4l8 8M12 4l-8 8"></path>',
    "folder": '<path d="M1.75 4.25a1.5 1.5 0 0 1 1.5-1.5h3l1.5 1.75h5a1.5 1.5 0 0 1 1.5 1.5v5.75a1.5 1.5 0 0 1-1.5 1.5H3.25a1.5 1.5 0 0 1-1.5-1.5z"></path>',
    "doc": '<path d="M4 1.75h5l3 3v9.5H4z"></path><path d="M9 1.75v3h3"></path>',
    "chevr": '<path d="M6 4l4 4-4 4"></path>',
    "chevd": '<path d="M4 6l4 4 4-4"></path>',
    "chevl": '<path d="M10 4L6 8l4 4"></path>',
    "hash": '<path d="M3 6h10M3 10h10M6.5 2.5l-1 11M10.5 2.5l-1 11"></path>',
    "link": '<path d="M6.5 9.5l3-3"></path><path d="M7 4.5l1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1"></path><path d="M9 11.5l-1 1a2.5 2.5 0 0 1-3.5-3.5l1-1"></path>',
    "back": '<path d="M13 8H3M7 4L3 8l4 4"></path>',
    "warn": '<path d="M8 2l6.5 11.5h-13z"></path><path d="M8 6.5v3M8 11.5v.01"></path>',
    "info": '<circle cx="8" cy="8" r="6"></circle><path d="M8 7.5v3.5M8 5v.01"></path>',
    "bulb": '<path d="M5.5 10.5a4.5 4.5 0 1 1 5 0V12h-5z"></path><path d="M6 14h4"></path>',
    "danger": '<path d="M5.5 1.75h5l3.75 3.75v5l-3.75 3.75h-5L1.75 10.5v-5z"></path><path d="M8 5v3.5M8 11v.01"></path>',
    "plus": '<path d="M8 3v10M3 8h10"></path>',
    "calendar": '<rect x="2.25" y="3.25" width="11.5" height="10.5" rx="1.5"></rect><path d="M2.25 6.5h11.5M5.5 1.75v3M10.5 1.75v3"></path>',
    "clock": '<circle cx="8" cy="8" r="6"></circle><path d="M8 4.5V8l2.5 1.5"></path>',
    "listb": '<path d="M6.5 4h7M6.5 8h7M6.5 12h7M3 4h.01M3 8h.01M3 12h.01"></path>',
    "text": '<path d="M3 4h10M3 8h10M3 12h6"></path>',
    "number": '<path d="M3.5 6L5 5v6M8 6.2a1.6 1.6 0 0 1 3.2.1c0 1.2-3.2 2.4-3.2 4.7h3.4"></path>',
    "checksq": '<rect x="2.25" y="2.25" width="11.5" height="11.5" rx="2.5"></rect><path d="M5 8.25l2 2L11 6"></path>',
    "tagshape": '<path d="M2.25 2.25h5.5l6 6-5.5 5.5-6-6z"></path><path d="M5.25 5.25h.01"></path>',
    "status": '<circle cx="8" cy="8" r="5.5"></circle><circle cx="8" cy="8" r="2"></circle>',
    "check": '<path d="M3 8.5l3.2 3L13 4.5"></path>',
    "refresh": '<path d="M13 3.5v3h-3"></path><path d="M12.6 6.5A5 5 0 1 0 13 9.5"></path>',
    "sort": '<path d="M5 3v10M2.5 10.5L5 13l2.5-2.5M11 13V3M8.5 5.5L11 3l2.5 2.5"></path>',
    "page": '<rect x="2.75" y="1.75" width="10.5" height="12.5" rx="2"></rect><path d="M5.5 5h5M5.5 8h5M5.5 11h3"></path>',
    "editor": '<path d="M3 4h10M3 8h10M3 12h6"></path>',
    "table": '<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.5"></rect><path d="M2.25 6.25h11.5M2.25 9.75h11.5M6.25 2.75v10.5"></path>',
    "heading": '<path d="M4 3v10M12 3v10M4 8h8"></path>',
    "quote": '<path d="M3 4v8M6 5h7M6 8h7M6 11h4"></path>',
    "code": '<path d="M6 4L2.5 8 6 12M10 4l3.5 4-3.5 4"></path>',
    "divider": '<path d="M2 8h12"></path>',
    "image": '<rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.5"></rect><circle cx="6" cy="6.5" r="1.25"></circle><path d="M13.5 11l-3.5-3.5-6 5.5"></path>',
    "vaulticon": '<path d="M1.75 4.25a1.5 1.5 0 0 1 1.5-1.5h3l1.5 1.75h5a1.5 1.5 0 0 1 1.5 1.5v5.75a1.5 1.5 0 0 1-1.5 1.5H3.25a1.5 1.5 0 0 1-1.5-1.5z"></path>',
}

FILLED = {"listb"}


def ic(name, size=16, sw=1.5, color=None, extra=""):
    st = f' style="color: {color};"' if color else ""
    return (f'<svg width="{size}" height="{size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" '
            f'stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"{st}{extra}>'
            f'{ICONS[name]}</svg>')


CHECK_SVG = ('<svg class="ck" width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="#fff" '
             'stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
             '<path d="M3 8.5l3.2 3L13 4.5"></path></svg>')


def checkbox(label, checked):
    c = " checked" if checked else ""
    return (f'<span class="cbw"><input type="checkbox" class="cb"{c} aria-label="{label}">{CHECK_SVG}</span>')


def doc(title, w, h, theme_root_html):
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{title}</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
{FONTS}
<style>{CSS}</style>
</helmet>
{theme_root_html}
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{{"$preview":{{"width":{w},"height":{h}}}}}'>
class Component extends DCLogic {{
renderVals() {{
return {{}};
}}
}}
</script>
</body>
</html>
"""


def window(theme, w, h, inner, extra=""):
    return (f'<div class="win t-{theme}" style="width: {w}px; height: {h}px;">\n{inner}\n{extra}\n</div>')


# ---------------------------------------------------------------- sidebar

TREE = [
    ("folder", "Homelab", True, ["Home server setup", "NAS", "Network notes"]),
    ("folder", "Journal", False, []),
    ("folder", "Recipes", False, []),
    ("folder", "Work", False, []),
    ("note", "Book recommendations"),
    ("note", "Gift ideas"),
    ("note", "Shopping list"),
]
TAGS = [("homelab", 3), ("recipes", 12), ("todo", 5), ("travel", 2)]


def sidebar_header(search_on=False, vault_on=False, vault_pop="", narrow=False):
    toggle = "" if narrow else f'<button class="ib" aria-label="Hide sidebar">{ic("sidebar")}</button>'
    close = f'<button class="close" aria-label="Close window">{ic("close", 12, 2.2)}</button>' if narrow else ""
    vault = (f'<span class="anch" style="flex: 1; min-width: 0;"><button class="vault{" on" if vault_on else ""}" style="width: 100%;">Notes {ic("chevd", 12, 2)}</button>{vault_pop}</span>')
    return (f'<div class="hb">{toggle}{vault}'
            f'<button class="ib{" on" if search_on else ""}" aria-label="Search">{ic("search")}</button>'
            f'<button class="ib" aria-label="New note">{ic("newnote")}</button>{close}</div>')


def tree(selected="Home server setup", ctx=None, ctx_pop="", hide=()):
    out = ['<nav class="list" aria-label="Vault">']
    for item in TREE:
        if item[0] == "folder":
            _, name, open_, children = item
            cls = "row ctx" if ctx == name else "row"
            row = (f'<button class="{cls}">{ic("chevd" if open_ else "chevr", 14, 1.8)}{ic("folder")}{name}</button>')
            if ctx == name:
                row = f'<span class="anch" style="display: flex;">{row}{ctx_pop}</span>'
            out.append(row)
            if open_:
                for c in children:
                    if c in hide:
                        continue
                    cls = "row ind" + (" sel" if c == selected else "") + (" ctx" if ctx == c else "")
                    row = f'<button class="{cls}">{ic("doc")}{c}</button>'
                    if ctx == c:
                        row = f'<span class="anch" style="display: flex;">{row}{ctx_pop}</span>'
                    out.append(row)
        else:
            name = item[1]
            if name in hide:
                continue
            cls = "row root" + (" sel" if name == selected else "") + (" ctx" if ctx == name else "")
            row = f'<button class="{cls}">{ic("doc")}{name}</button>'
            if ctx == name:
                row = f'<span class="anch" style="display: flex;">{row}{ctx_pop}</span>'
            out.append(row)
    out.append("</nav>")
    out.append('<div class="sect">Tags</div><nav class="list" aria-label="Tags">')
    for t, n in TAGS:
        out.append(f'<button class="row">{ic("hash")}{t}<span class="n">{n}</span></button>')
    out.append("</nav>")
    return "\n".join(out)


def sidebar(body, width=272, header=None):
    header = header if header is not None else sidebar_header()
    return f'<aside class="side" style="width: {width}px;">{header}{body}</aside>'


# ---------------------------------------------------------------- editor chrome

def backlinks_pop(width=330):
    return (f'<div class="pop right" style="top: calc(100% + 10px); right: -4px; width: {width}px;">'
            '<div class="ph">Linked from 3 notes</div>'
            '<a class="bl" href="#"><b>NAS</b><span>Nightly restic target for <mark>Home server setup</mark>.</span><em>Homelab</em></a>'
            '<a class="bl" href="#"><b>Network notes</b><span>The <mark>Home server setup</mark> box lives on VLAN 20.</span><em>Homelab</em></a>'
            '<a class="bl" href="#"><b>2026-W44 review</b><span>Finish the <mark>Home server setup</mark> before December.</span><em>Journal</em></a>'
            '</div>')


MAIN_MENU = ('<div class="pop right" style="top: calc(100% + 10px); right: -4px; width: max-content; min-width: 280px;">'
             '<button class="mi">New Window<span class="acc">Ctrl+Shift+N</span></button>'
             '<button class="mi">Show Markdown Syntax<span class="acc">Ctrl+M</span></button>'
             '<div class="sep"></div>'
             '<button class="mi">Insert…<span class="acc">Ctrl+/</span></button>'
             '<button class="mi">Rename Note…<span class="acc">F2</span></button>'
             '<button class="mi">Move Note to Trash</button>'
             '<div class="sep"></div>'
             '<button class="mi">Preferences<span class="acc">Ctrl+,</span></button>'
             '<button class="mi">Keyboard Shortcuts<span class="acc">Ctrl+?</span></button>'
             '<button class="mi">About Burrow</button>'
             '</div>')


def editor_header(folder="Homelab", backlinks=3, bl_on=False, bl_pop="", menu_on=False, menu_pop="",
                  sidebar_toggle=False, narrow=False, center=None):
    left = ""
    if narrow:
        left = f'<button class="ib" aria-label="Back to notes">{ic("back", 16, 1.6)}</button>'
    elif sidebar_toggle:
        left = f'<button class="ib" aria-label="Show sidebar">{ic("sidebar")}</button>'
    if narrow:
        mid = f'<span style="flex: 1; text-align: center; font-size: 14px;" class="dim">{center or folder}</span>'
    else:
        mid = f'<span class="dim" style="font-size: 14px; padding-left: 10px;">{folder}</span><span style="flex: 1;"></span>'
    bl = ""
    if backlinks is not None:
        bl = (f'<span class="anch"><button class="pillbtn{" on" if bl_on else ""}" aria-label="Backlinks, {backlinks} notes">'
              f'{ic("link", 16, 1.6)}{backlinks}</button>{bl_pop}</span>')
    menu = (f'<span class="anch"><button class="ib{" on" if menu_on else ""}" aria-label="Main menu">{ic("menu")}</button>{menu_pop}</span>')
    close = f'<button class="close" aria-label="Close window">{ic("close", 12, 2.2)}</button>'
    return f'<div class="hb">{left}{mid}{bl}{menu}{close}</div>'


# ---------------------------------------------------------------- note content

def props_block(add_on=False, add_pop="", due_on=False, due_pop="", compact=False):
    if compact:
        return ('<button class="props" style="display: flex; align-items: center; gap: 8px; width: 100%; background: transparent; border-left: 0; border-right: 0; height: 46px; font: 400 14px Inter, sans-serif; color: var(--dim); text-align: left; padding: 0 2px;">'
                '<span>In progress</span><span>· 2 tags · Due 14 Nov</span><span style="flex: 1;"></span>'
                f'{ic("chevr", 14, 1.8)}</button>')
    due_val = f'<span class="anch"><span class="val{" on" if due_on else ""}">14 Nov 2026</span>{due_pop}</span>'
    add = f'<span class="anch"><button class="add{" on" if add_on else ""}">{ic("plus", 14, 1.8)}Add property</button>{add_pop}</span>'
    return ('<div class="props">'
            f'<div class="prop"><span class="pl">{ic("text")}Status</span><span class="pv"><span class="val">In progress</span></span></div>'
            f'<div class="prop"><span class="pl">{ic("tagshape")}Tags</span><span class="pv"><span class="chip">homelab</span><span class="chip">linux</span></span></div>'
            f'<div class="prop"><span class="pl">{ic("calendar")}Due</span><span class="pv">{due_val}</span></div>'
            f'<div class="prop"><span class="pl">{ic("checksq")}Ordered parts</span><span class="pv">{checkbox("Ordered parts", True)}</span></div>'
            f'{add}</div>')


def callout(kind, title, body, icon):
    return (f'<div class="callout {kind}"><div class="ch">{ic(icon, 16, 1.6)}{title}</div><p>{body}</p></div>')


def network_svg(width=560):
    h = int(width * 220 / 560)
    return (f'<svg class="img" width="{width}" height="{h}" viewBox="0 0 560 220" role="img" aria-label="Network diagram: router, server and NAS">'
            '<rect x="30" y="70" width="140" height="80" rx="14" fill="#3584e4"></rect>'
            '<rect x="210" y="70" width="140" height="80" rx="14" fill="#2ec27e"></rect>'
            '<rect x="390" y="70" width="140" height="80" rx="14" fill="#ff7800"></rect>'
            '<path d="M170 110h40M350 110h40" stroke="#77767b" stroke-width="4"></path>'
            '<text x="100" y="116" fill="#ffffff" font-family="Inter, sans-serif" font-size="18" font-weight="600" text-anchor="middle">Router</text>'
            '<text x="280" y="116" fill="#ffffff" font-family="Inter, sans-serif" font-size="18" font-weight="600" text-anchor="middle">Server</text>'
            '<text x="460" y="116" fill="#ffffff" font-family="Inter, sans-serif" font-size="18" font-weight="600" text-anchor="middle">NAS</text>'
            '</svg>')


def H(term, text, search):
    """Highlight `term` in text if search is on."""
    if search and term in text:
        return text.replace(term, f'<mark class="hit">{term}</mark>')
    return text


def note_body(title="Home server setup", title_auto=False, props=None, cursor_bold=False, search=None,
              wikilink_typing=None, extra_after_intro="", tail=True, short=False, narrow=False):
    s = search
    parts = [f'<h1 class="ttl{" auto" if title_auto else ""}">{title}</h1>']
    parts.append(props if props is not None else props_block())
    parts.append('<p>Running on the old ThinkPad in the hall cupboard. Backups go to the <a class="wl" href="#">NAS</a> '
                 'every night, and the VLAN layout is in <a class="wl" href="#">the network notes</a>. <span class="tag">#homelab</span></p>')
    if wikilink_typing:
        parts.append(wikilink_typing)
    parts.append(extra_after_intro)
    parts.append(callout("warn", "Static IP", "The router forgets DHCP reservations after a firmware update. Check the reservation after every update.", "warn"))
    parts.append('<h2>To do</h2><ul class="tasks">')
    bold = ('Install <span class="syn">**</span><b>Fedora<span class="caret"></span> Server</b><span class="syn">**</span> on the SSD'
            if cursor_bold else 'Install <b>Fedora Server</b> on the SSD')
    parts.append(f'<li>{checkbox("Install Fedora Server on the SSD", True)}<span class="done">{bold}</span></li>')
    parts.append(f'<li>{checkbox("Set up Tailscale", True)}<span class="done">Set up Tailscale</span></li>')
    parts.append(f'<li>{checkbox("Move Jellyfin to Podman", False)}<span>Move Jellyfin to Podman</span></li>')
    parts.append(f'<li>{checkbox("Configure restic backups", False)}<span>Configure {H("restic", "restic", s)} backups <span class="tag">#todo</span></span></li></ul>')
    if short:
        return "\n".join(parts)
    parts.append('<h2>Services</h2>')
    if narrow:
        parts.append('<div class="tblw"><table><thead><tr><th>Service</th><th>Port</th></tr></thead><tbody>'
                     '<tr><td>Jellyfin</td><td class="mono">8096</td></tr><tr><td>Syncthing</td><td class="mono">8384</td></tr>'
                     '<tr><td>Pi-hole</td><td class="mono">53</td></tr></tbody></table></div>')
        return "\n".join(parts)
    parts.append('<div class="tblw"><table><thead><tr><th>Service</th><th>Port</th><th>Container</th></tr></thead><tbody>'
                 '<tr><td>Jellyfin</td><td class="mono">8096</td><td>Yes</td></tr>'
                 '<tr><td>Syncthing</td><td class="mono">8384</td><td>Yes</td></tr>'
                 '<tr><td>Pi-hole</td><td class="mono">53</td><td>No</td></tr></tbody></table></div>')
    if tail:
        parts.append(f'<h2>Backups</h2><p>{H("restic", "Nightly restic snapshots go to the NAS over SFTP.", s)}</p>'
                     f'<pre class="code"><span class="lang">bash</span><span class="k">{H("restic", "restic", s)}</span> -r sftp:nas:/backups/server backup /srv <span class="f">--exclude-caches</span></pre>')
    return "\n".join(parts)


def article(body, maxw=780, pad="20px 56px 0", narrow=False):
    if narrow:
        return f'<article class="md" style="padding: 12px 18px 0;">{body}</article>'
    return (f'<article class="md" style="padding: {pad}; max-width: {maxw}px; width: 100%; box-sizing: border-box; margin: 0 auto;">{body}</article>')


def main_col(header, content, extra="", banner=""):
    return f'<main class="col" style="flex: 1; position: relative;">{header}{banner}{content}{extra}</main>'


def desktop(theme, sidebar_html, main_html, extra="", w=1200, h=880):
    return window(theme, w, h, sidebar_html + main_html, extra)
