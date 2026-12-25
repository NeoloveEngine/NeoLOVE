#include <emscripten.h>
#include <stddef.h>
#include <stdint.h>

EM_JS(void, neolove_js_bootstrap, (), {
  if (typeof Module !== "object") {
    globalThis.Module = {};
  }

  const module = Module;
  const state = module.neoloveState || (module.neoloveState = {
    initialized: false,
    canvasWidth: 1,
    canvasHeight: 1,
    mouseX: 0,
    mouseY: 0,
    buttonsDown: [0, 0, 0, 0, 0],
    buttonsPressed: [0, 0, 0, 0, 0],
    buttonsReleased: [0, 0, 0, 0, 0],
    keysDown: Object.create(null),
    keysPressed: Object.create(null),
    keysReleased: Object.create(null),
    wheelX: 0,
    wheelY: 0,
    lastKey: "",
    charPressed: "",
    ctx: null,
    overlayEl: null,
    detailEl: null,
    statusEl: null,
    audio: {
      context: null,
      active: new Map(),
      active3d: new Map(),
      lastError: "",
      resumeHooksInstalled: false
    },
    media: {
      queue: [],
      current: null,
      cancelled: new Set(),
      streams: new Map(),
      stoppedErrors: new Map(),
      nextStreamId: 1,
      permissions: { microphone: "prompt", camera: "prompt" },
      permissionQueries: { microphone: false, camera: false },
      cleanupInstalled: false
    },
    fonts: new Map(),
    images: [],
    // Browsers keep canvases on the GPU, which is best for sprites drawn on a canvas
    // that is there too. `onCpu` is for pixels that change, and for drawing on a
    // canvas that is on the CPU: each draw would read them back first.
    newImage(width, height, onCpu) {
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      return { canvas, onCpu, ctx: canvas.getContext("2d", { willReadFrequently: onCpu }) };
    },
    readbacks: 0,
    texts: [],
    redraw: true
  });

  // Keep hot-reloaded pages created by an older bridge revision compatible.
  if (!state.audio.active3d) {
    state.audio.active3d = new Map();
  }

  const canvas = document.getElementById("canvas");
  if (!canvas) {
    throw new Error("NeoLOVE web runtime requires a <canvas id=\"canvas\"> element");
  }

  module.canvas = canvas;
  state.overlayEl = document.getElementById("overlay");
  state.detailEl = document.getElementById("detail");
  state.statusEl = state.detailEl || document.getElementById("status");
  canvas.tabIndex = 0;
  canvas.style.outline = "none";
  canvas.style.touchAction = "none";

  module.neoloveSetAudioError = (error) => {
    const message = String((error && error.message) || error || "unknown audio error");
    state.audio.lastError = message;
    console.error(message);
  };

  module.neoloveClearAudioError = () => {
    state.audio.lastError = "";
  };

  if (!state.media) {
    state.media = {
      queue: [],
      current: null,
      cancelled: new Set(),
      streams: new Map(),
      stoppedErrors: new Map(),
      nextStreamId: 1,
      permissions: { microphone: "prompt", camera: "prompt" },
      permissionQueries: { microphone: false, camera: false },
      cleanupInstalled: false
    };
  }

  module.neoloveMediaError = (error) => {
    const name = String((error && error.name) || "");
    const message = String((error && error.message) || error || "media capture failed");
    let code = "capture_failed";
    if (name === "NotAllowedError" || name === "SecurityError") {
      code = "permission_denied";
    } else if (name === "NotFoundError" || name === "DevicesNotFoundError") {
      code = "device_unavailable";
    } else if (name === "NotReadableError" || name === "TrackStartError") {
      code = "device_busy";
    } else if (name === "OverconstrainedError" || name === "ConstraintNotSatisfiedError") {
      code = "constraints_unsatisfied";
    } else if (name === "TypeError" || name === "NotSupportedError") {
      code = "unsupported";
    } else if (name === "AbortError") {
      code = "capture_failed";
    }
    return { code, message };
  };

  module.neoloveDisposeMediaEntry = (entry) => {
    if (!entry || entry.stopped) {
      return;
    }
    entry.stopped = true;
    try {
      entry.stream.getTracks().forEach((track) => track.stop());
    } catch (_error) {
    }
    if (entry.audio) {
      entry.audio.processor.onaudioprocess = null;
      try { entry.audio.source.disconnect(); } catch (_error) {}
      try { entry.audio.processor.disconnect(); } catch (_error) {}
      try { entry.audio.silence.disconnect(); } catch (_error) {}
      entry.audio.chunks.length = 0;
      entry.audio.available = 0;
    }
    if (entry.video) {
      try { entry.video.element.pause(); } catch (_error) {}
      entry.video.element.srcObject = null;
      entry.video.currentPixels = null;
    }
  };

  module.neoloveStopMediaStream = (streamId) => {
    const media = state.media;
    const entry = media && media.streams.get(streamId);
    if (!entry) {
      return false;
    }
    media.streams.delete(streamId);
    if (entry.lastError) {
      media.stoppedErrors.set(streamId, entry.lastError);
      if (media.stoppedErrors.size > 128) {
        media.stoppedErrors.delete(media.stoppedErrors.keys().next().value);
      }
    }
    module.neoloveDisposeMediaEntry(entry);
    return true;
  };

  if (!state.media.cleanupInstalled) {
    const stopAllMedia = () => {
      const ids = Array.from(state.media.streams.keys());
      ids.forEach((id) => module.neoloveStopMediaStream(id));
    };
    window.addEventListener("pagehide", stopAllMedia);
    window.addEventListener("beforeunload", stopAllMedia);
    state.media.cleanupInstalled = true;
  }

  module.neoloveEnsureAudioContext = () => {
    const AudioContextCtor = window.AudioContext || window.webkitAudioContext;
    if (!AudioContextCtor) {
      throw new Error("Web Audio API is not available in this browser");
    }
    if (!state.audio.context) {
      state.audio.context = new AudioContextCtor();
    }
    return state.audio.context;
  };

  module.neoloveStopAudioInstance = (soundId) => {
    const existing = state.audio.active.get(soundId);
    if (!existing) {
      return;
    }
    existing.stopped = true;
    state.audio.active.delete(soundId);
    try {
      if (existing.source) {
        existing.source.onended = null;
        existing.source.stop();
      }
    } catch (_error) {
    }
    try {
      if (existing.source) {
        existing.source.disconnect();
      }
    } catch (_error) {
    }
    try {
      if (existing.gain) {
        existing.gain.disconnect();
      }
    } catch (_error) {
    }
    try {
      if (existing.panner) {
        existing.panner.disconnect();
      }
    } catch (_error) {
    }
  };

  module.neoloveStopAudio3DInstance = (voiceId) => {
    const existing = state.audio.active3d.get(voiceId);
    if (!existing) {
      return;
    }
    existing.stopped = true;
    state.audio.active3d.delete(voiceId);
    try {
      if (existing.source) {
        existing.source.onended = null;
        existing.source.stop();
      }
    } catch (_error) {
    }
    try { if (existing.source) existing.source.disconnect(); } catch (_error) {}
    try { if (existing.gain) existing.gain.disconnect(); } catch (_error) {}
    try { if (existing.panner) existing.panner.disconnect(); } catch (_error) {}
  };

  if (!state.audio.resumeHooksInstalled) {
    const resumeAudio = () => {
      try {
        const context = module.neoloveEnsureAudioContext();
        if (context.state === "suspended") {
          const promise = context.resume();
          if (promise && typeof promise.catch === "function") {
            promise.catch(module.neoloveSetAudioError);
          }
        }
      } catch (error) {
        module.neoloveSetAudioError(error);
      }
    };
    window.addEventListener("pointerdown", resumeAudio, { passive: true });
    window.addEventListener("keydown", resumeAudio, { passive: true });
    window.addEventListener("touchstart", resumeAudio, { passive: true });
    state.audio.resumeHooksInstalled = true;
  }

  const normalizeKey = (event) => {
    switch (event.code) {
      case "ShiftLeft": return "leftshift";
      case "ShiftRight": return "rightshift";
      case "ControlLeft": return "leftcontrol";
      case "ControlRight": return "rightcontrol";
      case "AltLeft": return "leftalt";
      case "AltRight": return "rightalt";
      case "MetaLeft": return "leftsuper";
      case "MetaRight": return "rightsuper";
      default: break;
    }

    switch (event.key) {
      case " ": return "space";
      case "Escape": return "escape";
      case "Enter": return "enter";
      case "Tab": return "tab";
      case "Backspace": return "backspace";
      case "ArrowLeft": return "left";
      case "ArrowRight": return "right";
      case "ArrowUp": return "up";
      case "ArrowDown": return "down";
      default: break;
    }

    if (/^[a-zA-Z]$/.test(event.key)) {
      return event.key.toLowerCase();
    }
    if (/^[0-9]$/.test(event.key)) {
      return event.key;
    }
    if (/^F([1-9]|1[0-2])$/.test(event.key)) {
      return event.key.toLowerCase();
    }
    return null;
  };

  const buttonIndex = (button) => {
    switch (button) {
      case 0: return 0;
      case 1: return 1;
      case 2: return 2;
      default: return 3;
    }
  };

  const shouldAllowBrowserShortcut = (event) => {
    const key = typeof event.key === "string" ? event.key.toLowerCase() : "";
    if (key === "f12") {
      return true;
    }
    const primaryModifier = event.ctrlKey || event.metaKey;
    const secondaryModifier = event.shiftKey || event.altKey;
    if (!primaryModifier || !secondaryModifier) {
      return false;
    }
    return key === "i" || key === "j" || key === "c";
  };

  const shouldOpenBrowserContextMenu = (event) => {
    return event.button === 2 && event.shiftKey;
  };

  const syncCanvasSize = () => {
    const rect = canvas.getBoundingClientRect();
    let logicalWidth = Math.max(rect.width, canvas.clientWidth, 1);
    let logicalHeight = Math.max(rect.height, canvas.clientHeight, 1);
    if (logicalWidth <= 1 && window.innerWidth > 1) {
      logicalWidth = window.innerWidth;
    }
    if (logicalHeight <= 1 && window.innerHeight > 1) {
      logicalHeight = window.innerHeight;
    }
    const dpr = window.devicePixelRatio || 1;
    state.devicePixelRatio = dpr;
    const width = Math.max(1, Math.round(logicalWidth * dpr));
    const height = Math.max(1, Math.round(logicalHeight * dpr));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      if (state.ctx) {
        state.ctx.imageSmoothingEnabled = false;
      }
      state.redraw = true;
    }
    state.canvasWidth = canvas.width || width;
    state.canvasHeight = canvas.height || height;
  };

  state.syncCanvasSize = syncCanvasSize;

  const queueCanvasSizeRefresh = () => {
    if (state.resizeRafQueued) {
      return;
    }
    state.resizeRafQueued = true;
    requestAnimationFrame(() => {
      state.resizeRafQueued = false;
      syncCanvasSize();
    });
  };

  const updateMouse = (event) => {
    const rect = canvas.getBoundingClientRect();
    const logicalWidth = rect.width || 1;
    const logicalHeight = rect.height || 1;
    state.mouseX = ((event.clientX - rect.left) * state.canvasWidth) / logicalWidth;
    state.mouseY = ((event.clientY - rect.top) * state.canvasHeight) / logicalHeight;
  };

  if (!state.initialized) {
    canvas.addEventListener("contextmenu", (event) => {
      if (shouldOpenBrowserContextMenu(event)) {
        return;
      }
      event.preventDefault();
    });

    canvas.addEventListener("mousedown", (event) => {
      if (shouldOpenBrowserContextMenu(event)) {
        return;
      }
      canvas.focus();
      updateMouse(event);
      const index = buttonIndex(event.button);
      if (!state.buttonsDown[index]) {
        state.buttonsPressed[index] = 1;
      }
      state.buttonsDown[index] = 1;
      event.preventDefault();
    });

    window.addEventListener("mouseup", (event) => {
      const index = buttonIndex(event.button);
      if (state.buttonsDown[index]) {
        state.buttonsReleased[index] = 1;
      }
      state.buttonsDown[index] = 0;
    });

    canvas.addEventListener("mousemove", (event) => {
      updateMouse(event);
    });

    canvas.addEventListener("wheel", (event) => {
      state.wheelX += event.deltaX / 40.0;
      state.wheelY += event.deltaY / -40.0;
      updateMouse(event);
      event.preventDefault();
    }, { passive: false });

    window.addEventListener("keydown", (event) => {
      if (shouldAllowBrowserShortcut(event)) {
        return;
      }
      const key = normalizeKey(event);
      if (!key) {
        return;
      }
      if (!state.keysDown[key]) {
        state.keysPressed[key] = 1;
      }
      state.keysDown[key] = 1;
      state.lastKey = key;
      if (
        event.key.length === 1 &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        state.charPressed = event.key;
      }
      event.preventDefault();
    });

    window.addEventListener("keyup", (event) => {
      if (shouldAllowBrowserShortcut(event)) {
        return;
      }
      const key = normalizeKey(event);
      if (!key) {
        return;
      }
      if (state.keysDown[key]) {
        state.keysReleased[key] = 1;
      }
      delete state.keysDown[key];
      event.preventDefault();
    });

    window.addEventListener("resize", syncCanvasSize);
    if (!state.resizeObserver && typeof ResizeObserver === "function") {
      state.resizeObserver = new ResizeObserver(() => {
        queueCanvasSizeRefresh();
      });
      state.resizeObserver.observe(canvas);
      if (canvas.parentElement) {
        state.resizeObserver.observe(canvas.parentElement);
      }
    }
    state.initialized = true;
  }

  syncCanvasSize();
  queueCanvasSizeRefresh();

  if (state.statusEl) {
    state.statusEl.textContent = "Loading...";
    state.statusEl.dataset.state = "loading";
  }
});

EM_JS(int, neolove_js_canvas_width, (), {
  const state = Module.neoloveState;
  if (!state) return 1;
  if (state.devicePixelRatio !== (window.devicePixelRatio || 1)) state.syncCanvasSize();
  return state.canvasWidth;
});

EM_JS(int, neolove_js_canvas_height, (), {
  return Module.neoloveState ? Module.neoloveState.canvasHeight : 1;
});

EM_JS(double, neolove_js_mouse_x, (), {
  return Module.neoloveState ? Module.neoloveState.mouseX : 0.0;
});

EM_JS(double, neolove_js_mouse_y, (), {
  return Module.neoloveState ? Module.neoloveState.mouseY : 0.0;
});

EM_JS(double, neolove_js_wheel_x, (), {
  return Module.neoloveState ? Module.neoloveState.wheelX : 0.0;
});

EM_JS(double, neolove_js_wheel_y, (), {
  return Module.neoloveState ? Module.neoloveState.wheelY : 0.0;
});

EM_JS(void, neolove_js_read_buttons, (const char* key_names, uint8_t* states), {
  const state = Module.neoloveState;
  if (!state) return;
  const keys = state.inputKeyNames || (state.inputKeyNames = UTF8ToString(key_names).trimEnd().split(" "));
  const { keysDown, keysPressed, keysReleased, buttonsDown, buttonsPressed, buttonsReleased } = state;
  const pack = (down, pressed, released) => (down ? 1 : 0) | (pressed ? 2 : 0) | (released ? 4 : 0);
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i];
    HEAPU8[states + i] = pack(keysDown[key], keysPressed[key], keysReleased[key]);
  }
  // Match the four Web mouse buttons in main_web.rs.
  for (let i = 0; i < 4; i++) {
    HEAPU8[states + keys.length + i] = pack(buttonsDown[i], buttonsPressed[i], buttonsReleased[i]);
  }
});

EM_JS(int, neolove_js_take_last_key, (char* buffer, int capacity), {
  const state = Module.neoloveState;
  if (!state || !state.lastKey || capacity <= 0) {
    return 0;
  }
  const value = state.lastKey;
  state.lastKey = "";
  const required = lengthBytesUTF8(value) + 1;
  if (required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

EM_JS(int, neolove_js_take_char, (char* buffer, int capacity), {
  const state = Module.neoloveState;
  if (!state || !state.charPressed || capacity <= 0) {
    return 0;
  }
  const value = state.charPressed;
  state.charPressed = "";
  const required = lengthBytesUTF8(value) + 1;
  if (required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

EM_JS(void, neolove_js_begin_frame, (), {
  const state = Module.neoloveState;
  if (!state) {
    return;
  }
  state.buttonsPressed.fill(0);
  state.buttonsReleased.fill(0);
  state.keysPressed = Object.create(null);
  state.keysReleased = Object.create(null);
  state.wheelX = 0;
  state.wheelY = 0;
  state.lastKey = "";
  state.charPressed = "";
});

EM_JS(void, neolove_js_present_rgba, (const uint8_t* pixels, int width, int height), {
  const state = Module.neoloveState;
  const ctx = Module.neoloveContext();
  if (!ctx) return;
  const expectedBytes = width * height * 4;
  try {
    let frame = state.frameImageData;
    if (!frame || frame.width !== width || frame.height !== height ||
        frame.data.buffer !== HEAPU8.buffer || frame.data.byteOffset !== pixels) {
      // Rebuild the view if WebAssembly memory grows or the framebuffer moves.
      const rgba = new Uint8ClampedArray(HEAPU8.buffer, pixels, expectedBytes);
      frame = state.frameImageData = new ImageData(rgba, width, height);
    }
    ctx.putImageData(frame, 0, 0);
  } catch (error) {
    console.warn("[NeoLOVE debug] putImageData failed", error);
  }
});

EM_JS(int, neolove_js_capture_rgba, (uint8_t* pixels, int width, int height), {
  const state = Module.neoloveState;
  const ctx = Module.neoloveContext();
  if (!ctx || !pixels || width <= 0 || height <= 0) {
    return 0;
  }
  try {
    const frame = ctx.getImageData(0, 0, width, height);
    HEAPU8.set(frame.data, pixels);
    // Browsers move a canvas that is read often to the CPU. Its images follow.
    if (++state.readbacks === 3) {
      state.images.forEach((image, slot) => {
        if (!image || image.onCpu || !image.ctx) return;
        const { width, height } = image.canvas;
        const copy = state.newImage(width, height, true);
        // Chromium draws a copy made with drawImage as slowly as the original.
        copy.ctx.putImageData(image.ctx.getImageData(0, 0, width, height), 0, 0);
        image.canvas.width = image.canvas.height = 0;
        state.images[slot] = copy;
      });
    }
    return 1;
  } catch (error) {
    if (!state.captureFailedLogged) {
      state.captureFailedLogged = true;
      console.warn("NeoLOVE could not capture the web canvas for a full-frame effect", error);
    }
    return 0;
  }
});

EM_JS(int, neolove_js_can_draw_opaque_meshes, (int antialiasing_mode), {
  const state = Module.neoloveState;
  const canvas = Module.canvas;
  if (!state || !canvas) return 0;
  const supersample = antialiasing_mode === 2 && state.devicePixelRatio < 2 &&
    canvas.width * canvas.height <= 960 * 540;
  const key = antialiasing_mode !== 0 && !supersample ? 1 : 0;
  const renderer = state.shaderRenderers?.get(key);
  if (!renderer) return 1;
  return !!renderer.gl && !renderer.gl.isContextLost() &&
    canvas.width <= renderer.maxSize && canvas.height <= renderer.maxSize &&
    renderer.programs.get(null) !== null;
});

EM_JS(int, neolove_js_draw_shader, (
  uint32_t program_id,
  const char* fragment_source_ptr,
  const char* bindings_json_ptr,
  const float* uniforms_ptr,
  const float* vertices_ptr,
  int vertex_count,
  const void* textures_ptr,
  int antialiasing_mode,
  int depth_test,
  int half_resolution
), {
  const state = Module.neoloveState;
  const canvas = Module.canvas;
  if (!state || !canvas) return 0;
  if (vertex_count === 0) return 1;
  const queueOnly = vertex_count < 0;
  const opaqueMeshes = fragment_source_ptr === 0;

  const aaMode = Math.max(0, Math.min(2, antialiasing_mode | 0));
  // Use hardware edge AA for 2D. Supersampling a fullscreen effect
  // shades every interior fragment four times and can dominate frame time.
  const supersample = depth_test && aaMode === 2 && state.devicePixelRatio < 2 &&
    canvas.width * canvas.height <= 960 * 540;
  const contextKey = half_resolution ? 2 : (aaMode !== 0 && !supersample ? 1 : 0);
  state.shaderRenderers = state.shaderRenderers || new Map();
  let shaderRenderer = state.shaderRenderers.get(contextKey);
  if (!shaderRenderer) {
    const rendererCanvas = document.createElement("canvas");
    rendererCanvas.width = 1;
    rendererCanvas.height = 1;
    const contextOptions = {
      alpha: true,
      premultipliedAlpha: true,
      antialias: contextKey === 1,
      depth: !half_resolution,
      preserveDrawingBuffer: true,
      powerPreference: "high-performance"
    };
    const rendererGl = rendererCanvas.getContext("webgl", contextOptions)
      || rendererCanvas.getContext("experimental-webgl", contextOptions);
    shaderRenderer = {
      canvas: rendererCanvas,
      gl: rendererGl,
      programs: new Map(),
      programSources: new Map(),
      surfacePrograms: new Set(),
      textures: new Map(),
      attributeMask: 0,
      vertexBuffer: null,
      whiteTexture: null,
      maxSize: rendererGl ? rendererGl.getParameter(rendererGl.MAX_RENDERBUFFER_SIZE) : 0,
      maxTextureSize: rendererGl ? rendererGl.getParameter(rendererGl.MAX_TEXTURE_SIZE) : 0,
      packed: null
    };
    state.shaderRenderers.set(contextKey, shaderRenderer);
    rendererCanvas.addEventListener("webglcontextlost", (event) => event.preventDefault());
    rendererCanvas.addEventListener("webglcontextrestored", () => {
      // Restoring a context invalidates GL objects, but the canvas and its context
      // can be reused. Creating another context here can exhaust a device's limit.
      shaderRenderer.programs.clear();
      shaderRenderer.textures.clear();
      shaderRenderer.vertexBuffer = shaderRenderer.whiteTexture = null;
      shaderRenderer.vertexShader = shaderRenderer.opaqueVertexShader = shaderRenderer.surfaceVertexShader = null;
      shaderRenderer.attributeMask = 0;
    });
  }
  const glCanvas = shaderRenderer.canvas;
  const gl = shaderRenderer.gl;
  if (!gl || gl.isContextLost()) return 0;
  const maxSize = shaderRenderer.maxSize;
  const renderScale = half_resolution ? 0.5 : (supersample &&
    canvas.width * 2 <= maxSize && canvas.height * 2 <= maxSize ? 2 : 1);
  const targetWidth = Math.max(1, Math.ceil(canvas.width * renderScale));
  const targetHeight = Math.max(1, Math.ceil(canvas.height * renderScale));
  if (targetWidth > maxSize || targetHeight > maxSize) return 0;
  const scaleX = targetWidth / canvas.width;
  const scaleY = targetHeight / canvas.height;

  let programKey = null;
  if (!opaqueMeshes) {
    programKey = shaderRenderer.programSources.get(program_id);
    if (programKey === undefined) {
      programKey = UTF8ToString(fragment_source_ptr);
      const sources = shaderRenderer.programSources;
      if (sources.size >= 256) sources.delete(sources.keys().next().value);
      sources.set(program_id, programKey);
      if (programKey.includes("varying vec3 neolove_position;")) shaderRenderer.surfacePrograms.add(program_id);
    }
  }

  // The engine declares these varyings in shaders that read their surface.
  const surface = !opaqueMeshes && shaderRenderer.surfacePrograms.has(program_id);
  const vertexSource = opaqueMeshes ? `
attribute vec4 a_pos;
attribute vec4 a_color;
varying mediump vec4 color;
void main() {
  gl_Position = a_pos;
  color = a_color;
}` : surface ? `
attribute vec3 a_pos;
attribute vec2 a_uv;
attribute vec4 a_color;
attribute float a_w;
attribute vec3 a_world;
attribute vec3 a_normal;
attribute vec3 a_view;
attribute vec4 a_base;
varying mediump vec2 uv;
varying mediump vec4 color;
varying vec3 neolove_position;
varying vec3 neolove_normal;
varying vec3 neolove_view;
varying vec4 neolove_base;
void main() {
  gl_Position = vec4(a_pos * a_w, a_w);
  uv = a_uv;
  color = a_color;
  neolove_position = a_world;
  neolove_normal = a_normal;
  neolove_view = a_view;
  neolove_base = a_base;
}` : `
attribute vec3 a_pos;
attribute vec2 a_uv;
attribute vec4 a_color;
varying mediump vec2 uv;
varying mediump vec4 color;
void main() {
  gl_Position = vec4(a_pos, 1.0);
  uv = a_uv;
  color = a_color;
}`;
  const compileShader = (type, source) => {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    return shader;
  };

  const fragmentSource = opaqueMeshes ? `
precision mediump float;
varying mediump vec4 color;
void main() {
  gl_FragColor = color;
}` : programKey;
  let programInfo = shaderRenderer.programs.get(programKey);
  if (programInfo === null) return 0;
  const failProgram = (error) => {
    if (programInfo) gl.deleteProgram(programInfo.program);
    shaderRenderer.programs.set(programKey, null);
    console.debug("NeoLOVE WebGL shader could not compile", error);
    return 0;
  };
  if (programInfo === undefined) {
    if (shaderRenderer.programs.size >= 256) {
      const oldest = shaderRenderer.programs.keys().next().value;
      const entry = shaderRenderer.programs.get(oldest);
      if (entry) gl.deleteProgram(entry.program);
      shaderRenderer.programs.delete(oldest);
    }
    try {
      const shaderKey = opaqueMeshes ? "opaqueVertexShader" : surface ? "surfaceVertexShader" : "vertexShader";
      const vs = shaderRenderer[shaderKey] || (shaderRenderer[shaderKey] = compileShader(gl.VERTEX_SHADER, vertexSource));
      const fs = compileShader(gl.FRAGMENT_SHADER, fragmentSource);
      const program = gl.createProgram();
      programInfo = { program, vs, fs };
      gl.attachShader(program, vs);
      gl.attachShader(program, fs);
      gl.bindAttribLocation(program, 0, "a_pos");
      gl.bindAttribLocation(program, 1, "a_uv");
      gl.bindAttribLocation(program, 2, "a_color");
      if (surface) {
        ["a_w", "a_world", "a_normal", "a_view", "a_base"]
          .forEach((name, index) => gl.bindAttribLocation(program, 3 + index, name));
      }
      gl.linkProgram(program);
      // The attached fragment stays valid through linking and diagnostics.
      gl.deleteShader(fs);
      shaderRenderer.programs.set(programKey, programInfo);
    } catch (error) {
      return failProgram(error);
    }
  }
  if (queueOnly) return 1;

  if (programInfo.fs) {
    const { program, vs, fs } = programInfo;
    try {
      // Checking COMPILE_STATUS before linking would synchronize each shader.
      // Wait only when the program is first drawn, after queuing other links.
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
        const logs = [gl.getProgramInfoLog(program), gl.getShaderInfoLog(vs), gl.getShaderInfoLog(fs)];
        throw new Error(logs.filter(Boolean).join("\n") || "unknown shader link error");
      }
      gl.detachShader(program, fs);
      const bindings = opaqueMeshes ? { textures: [], floats: [] } : JSON.parse(UTF8ToString(bindings_json_ptr));
      programInfo = {
        program,
        aPos: gl.getAttribLocation(program, "a_pos"),
        aUv: gl.getAttribLocation(program, "a_uv"),
        aColor: gl.getAttribLocation(program, "a_color"),
        // Location, size and place in the vertex of what only surfaces have.
        surface: surface ? [["a_w", 1, 9], ["a_world", 3, 10], ["a_normal", 3, 13], ["a_view", 3, 16], ["a_base", 4, 19]]
          .map(([name, size, at]) => [gl.getAttribLocation(program, name), size, at]) : [],
        invFragScale: gl.getUniformLocation(program, "neolove_InvFragScale"),
        samplersInitialized: false,
        textures: ["Texture", ...bindings.textures]
          .map((name, slot) => ({ location: gl.getUniformLocation(program, name), slot }))
          .filter(({ location }) => location !== null),
        floats: bindings.floats
          .map(([name, size], slot) => ({ location: gl.getUniformLocation(program, name), size, slot }))
          .filter(({ location }) => location !== null)
      };
      shaderRenderer.programs.set(programKey, programInfo);
    } catch (error) {
      return failProgram(error);
    }
  }

  if (glCanvas.width !== targetWidth) glCanvas.width = targetWidth;
  if (glCanvas.height !== targetHeight) glCanvas.height = targetHeight;

  const strideFloats = opaqueMeshes ? 8 : surface ? 23 : 9;
  const count = vertex_count * strideFloats;
  const start = vertices_ptr >>> 2;
  let packed = HEAPF32.subarray(start, start + count);
  let sx = 0, sy = 0, ex = canvas.width, ey = canvas.height;
  if (!opaqueMeshes) {
    if (!shaderRenderer.packed || shaderRenderer.packed.length < count) {
      shaderRenderer.packed = new Float32Array(Math.max(count, 256, (shaderRenderer.packed?.length || 0) * 2));
    }
    shaderRenderer.packed.set(packed);
    packed = shaderRenderer.packed.subarray(0, count);
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (let index = 0; index < vertex_count; index += 1) {
      const offset = index * strideFloats;
      const x = packed[offset];
      const y = packed[offset + 1];
      minX = Math.min(minX, x); minY = Math.min(minY, y);
      maxX = Math.max(maxX, x); maxY = Math.max(maxY, y);
      packed[offset] = (x / Math.max(1, canvas.width)) * 2 - 1;
      packed[offset + 1] = 1 - (y / Math.max(1, canvas.height)) * 2;
      packed[offset + 2] = Math.max(-1, Math.min(1, packed[offset + 2] * 2 - 1));
    }
    sx = Math.max(0, Math.floor(minX));
    sy = Math.max(0, Math.floor(minY));
    ex = Math.min(canvas.width, Math.ceil(maxX));
    ey = Math.min(canvas.height, Math.ceil(maxY));
  }
  if (ex <= sx || ey <= sy) return 1;

  const buffer = shaderRenderer.vertexBuffer || (shaderRenderer.vertexBuffer = gl.createBuffer());
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, packed, gl.STREAM_DRAW);
  gl.viewport(0, 0, glCanvas.width, glCanvas.height);
  if (depth_test) {
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.depthMask(true);
  } else {
    gl.disable(gl.DEPTH_TEST);
  }
  gl.enable(gl.BLEND);
  gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  if (!state.pendingShaderDraw) {
    gl.disable(gl.SCISSOR_TEST);
    gl.clearColor(0, 0, 0, 0);
    gl.clearDepth(1.0);
    gl.clear(gl.COLOR_BUFFER_BIT | (depth_test ? gl.DEPTH_BUFFER_BIT : 0));
  }
  gl.enable(gl.SCISSOR_TEST);
  const scissorX = Math.floor(sx * scaleX);
  const scissorY = Math.floor((canvas.height - ey) * scaleY);
  gl.scissor(scissorX, scissorY, Math.ceil(ex * scaleX) - scissorX,
    Math.ceil((canvas.height - sy) * scaleY) - scissorY);
  gl.useProgram(programInfo.program);
  if (programInfo.invFragScale !== null) {
    gl.uniform2f(programInfo.invFragScale, 1 / scaleX, 1 / scaleY);
  }

  // Optimized-out attributes must not keep fetching from the previous
  // program's vertex layout after STREAM_DRAW replaces the buffer.
  let attributeMask = 0;
  for (const index of [programInfo.aPos, programInfo.aUv, programInfo.aColor, ...programInfo.surface.map(([index]) => index)]) {
    if (index >= 0) attributeMask |= 1 << index;
  }
  const changedAttributes = shaderRenderer.attributeMask ^ attributeMask;
  for (let index = 0; index < 8; index += 1) {
    const bit = 1 << index;
    if (!(changedAttributes & bit)) continue;
    if (attributeMask & bit) gl.enableVertexAttribArray(index);
    else gl.disableVertexAttribArray(index);
  }
  shaderRenderer.attributeMask = attributeMask;

  const stride = strideFloats * 4;
  if (programInfo.aPos >= 0) {
    gl.vertexAttribPointer(programInfo.aPos, opaqueMeshes ? 4 : 3, gl.FLOAT, false, stride, 0);
  }
  if (programInfo.aUv >= 0) {
    gl.vertexAttribPointer(programInfo.aUv, 2, gl.FLOAT, false, stride, 3 * 4);
  }
  if (programInfo.aColor >= 0) {
    gl.vertexAttribPointer(programInfo.aColor, 4, gl.FLOAT, false, stride, (opaqueMeshes ? 4 : 5) * 4);
  }
  for (const [index, size, at] of programInfo.surface) {
    if (index >= 0) gl.vertexAttribPointer(index, size, gl.FLOAT, false, stride, at * 4);
  }

  for (const { location, slot } of programInfo.textures) {
    // Keep the layout in sync with the Rust WebShaderTexture ABI.
    const descriptor = textures_ptr + slot * 32;
    const revision = HEAPF64[descriptor >> 3];
    const index = descriptor >> 2;
    const pixels = HEAPU32[index + 2];
    const id = HEAPU32[index + 3];
    const width = HEAPU32[index + 4];
    const height = HEAPU32[index + 5];
    const linear = HEAP32[index + 6];
    if (width > shaderRenderer.maxTextureSize || height > shaderRenderer.maxTextureSize) return 0;
    gl.activeTexture(gl.TEXTURE0 + slot);
    if (pixels && width && height) {
      const key = id * 2 + linear;
      let cached = shaderRenderer.textures.get(key);
      if (!cached) {
        if (shaderRenderer.textures.size >= 512) {
          const oldest = shaderRenderer.textures.keys().next().value;
          gl.deleteTexture(shaderRenderer.textures.get(oldest).texture);
          shaderRenderer.textures.delete(oldest);
        }
        cached = { texture: gl.createTexture(), revision: -1 };
        gl.bindTexture(gl.TEXTURE_2D, cached.texture);
        const filter = linear ? gl.LINEAR : gl.NEAREST;
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      } else {
        gl.bindTexture(gl.TEXTURE_2D, cached.texture);
        shaderRenderer.textures.delete(key);
      }
      shaderRenderer.textures.set(key, cached);
      if (cached.revision !== revision) {
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE,
          HEAPU8.subarray(pixels, pixels + width * height * 4));
        cached.revision = revision;
      }
    } else if (shaderRenderer.whiteTexture) {
      gl.bindTexture(gl.TEXTURE_2D, shaderRenderer.whiteTexture);
    } else {
      shaderRenderer.whiteTexture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, shaderRenderer.whiteTexture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE,
        new Uint8Array([255, 255, 255, 255]));
    }
    if (!programInfo.samplersInitialized) gl.uniform1i(location, slot);
  }
  programInfo.samplersInitialized = true;

  const floats = uniforms_ptr >> 2;
  for (const { location, size, slot } of programInfo.floats) {
    const i = floats + slot * 4;
    if (size === 1) gl.uniform1f(location, HEAPF32[i]);
    else if (size === 2) gl.uniform2f(location, HEAPF32[i], HEAPF32[i + 1]);
    else if (size === 3) gl.uniform3f(location, HEAPF32[i], HEAPF32[i + 1], HEAPF32[i + 2]);
    else gl.uniform4f(location, HEAPF32[i], HEAPF32[i + 1], HEAPF32[i + 2], HEAPF32[i + 3]);
  }

  gl.drawArrays(gl.TRIANGLES, 0, vertex_count);
  if (gl.isContextLost()) return 0;
  const pending = state.pendingShaderDraw;
  if (pending) {
    pending.sx = Math.min(pending.sx, sx);
    pending.sy = Math.min(pending.sy, sy);
    pending.ex = Math.max(pending.ex, ex);
    pending.ey = Math.max(pending.ey, ey);
  } else {
    state.pendingShaderDraw = { glCanvas, gl, scaleX, scaleY, sx, sy, ex, ey };
  }
  return 1;
});

EM_JS(void, neolove_js_flush_shaders, (), {
  const state = Module.neoloveState;
  const canvas = Module.canvas;
  const pending = state?.pendingShaderDraw;
  if (!pending || !canvas) return;
  state.pendingShaderDraw = null;
  const { glCanvas, gl, scaleX, scaleY, sx, sy, ex, ey } = pending;
  if (gl.isContextLost()) return;
  const ctx = Module.neoloveContext();
  if (!ctx) return;
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalCompositeOperation = "source-over";
  ctx.imageSmoothingEnabled = scaleX !== 1 || scaleY !== 1;
  ctx.drawImage(
    glCanvas,
    sx * scaleX,
    sy * scaleY,
    (ex - sx) * scaleX,
    (ey - sy) * scaleY,
    sx, sy, ex - sx, ey - sy
  );
  ctx.restore();
});

// The canvas that players see. Every drawing function gets its context here.
EM_JS(void, neolove_js_canvas_context, (), {
  Module.neoloveContext = () => {
    const state = Module.neoloveState;
    const canvas = Module.canvas;
    if (!state || !canvas) return null;
    if (!state.ctx) {
      state.ctx = canvas.getContext("2d", { alpha: false }) || canvas.getContext("2d");
      if (!state.ctx) {
        if (!state.missingContextLogged) {
          state.missingContextLogged = true;
          console.warn("[NeoLOVE debug] failed to acquire a 2D canvas context");
        }
        return null;
      }
      state.ctx.imageSmoothingEnabled = false;
      state.redraw = true;
      canvas.addEventListener("contextrestored", () => { state.redraw = true; });
    }
    return state.ctx;
  };
});

// Whether the canvas may show something else than what was last drawn on it.
EM_JS(int, neolove_js_take_redraw, (), {
  const state = Module.neoloveState;
  if (!state || !Module.neoloveContext()) return 1;
  const redraw = state.redraw;
  state.redraw = false;
  return redraw ? 1 : 0;
});

// `tint` holds red, green and blue. Canvas has no tint, so each one is an image.
EM_JS(void, neolove_js_set_image, (uint32_t slot, const uint8_t* pixels, uint32_t width, uint32_t height, uint32_t tint), {
  const state = Module.neoloveState;
  let image = state.images[slot];
  const onCpu = !!image || state.readbacks >= 3;
  if (!image || image.onCpu !== onCpu) {
    if (image) image.canvas.width = image.canvas.height = 0;
    image = state.images[slot] = state.newImage(width, height, onCpu);
  } else {
    if (image.canvas.width !== width) image.canvas.width = width;
    if (image.canvas.height !== height) image.canvas.height = height;
  }
  if (!image.ctx) return;
  let rgba = new Uint8ClampedArray(HEAPU8.buffer, pixels, width * height * 4);
  if (tint !== 0xffffff) {
    rgba = rgba.slice();
    const red = (tint & 255) / 255;
    const green = ((tint >>> 8) & 255) / 255;
    const blue = (tint >>> 16) / 255;
    for (let i = 0; i < rgba.length; i += 4) {
      rgba[i] *= red;
      rgba[i + 1] *= green;
      rgba[i + 2] *= blue;
    }
  }
  image.ctx.putImageData(new ImageData(rgba, width, height), 0, 0);
});

EM_JS(void, neolove_js_free_images, (const uint32_t* slots, size_t count), {
  const images = Module.neoloveState.images;
  for (let i = slots >>> 2, end = i + count; i < end; i++) {
    const image = images[HEAPU32[i]];
    // Safari keeps the memory of a canvas until it is made small.
    if (image) image.canvas.width = image.canvas.height = 0;
    images[HEAPU32[i]] = undefined;
  }
});

EM_JS(void, neolove_js_free_texts, (const uint32_t* slots, size_t count), {
  const texts = Module.neoloveState.texts;
  for (let i = slots >>> 2, end = i + count; i < end; i++) texts[HEAPU32[i]] = undefined;
});

// Remember a text. `numbers` is what `text_layout` in web_canvas.rs returns.
EM_JS(void, neolove_js_set_text, (uint32_t slot, const char* message, const char* font_path_ptr, const float* numbers), {
  const state = Module.neoloveState;
  const [w, h, scale, minScale, alignX, alignY, textScale, wrap, padX, padY,
    lineSpacing, letterSpacing, customFont] = HEAPF32.subarray(numbers >>> 2, (numbers >>> 2) + 13);
  state.texts[slot] = {
    text: UTF8ToString(message), fontPath: UTF8ToString(font_path_ptr),
    w, h, scale, minScale, alignX, alignY, textScale, wrap, padX, padY, lineSpacing, letterSpacing, customFont,
    fontEntry: null, family: null, font: "", lines: [], clip: false
  };
  if (state.layoutText) return;

  const hashString = (value) => {
    let hash = 0;
    for (let i = 0; i < value.length; i += 1) {
      hash = ((hash << 5) - hash + value.charCodeAt(i)) | 0;
    }
    return hash;
  };
  const ensureCustomFont = (path) => {
    if (!path || typeof FontFace === "undefined" || typeof FS === "undefined") {
      return null;
    }
    state.fonts = state.fonts || new Map();
    let entry = state.fonts.get(path);
    if (entry) {
      return entry;
    }
    const family = `NeoLOVE_${state.fonts.size}_${Math.abs(hashString(path))}`;
    entry = { family, loaded: false, failed: false };
    state.fonts.set(path, entry);
    try {
      const bytes = FS.readFile(path);
      const face = new FontFace(family, bytes);
      entry.face = face;
      face.load().then((loadedFace) => {
        document.fonts.add(loadedFace);
        entry.loaded = true;
        state.redraw = true;
      }).catch((error) => {
        entry.failed = true;
        if (!entry.logged) {
          entry.logged = true;
          console.warn(`NeoLOVE failed to load web font '${path}'`, error);
        }
      });
    } catch (error) {
      entry.failed = true;
      if (!entry.logged) {
        entry.logged = true;
        console.warn(`NeoLOVE failed to read web font '${path}'`, error);
      }
    }
    return entry;
  };
  // Widths of single letters, by font.
  const widths = new Map();

  state.layoutText = (ctx, item) => {
    const { text, w, h, letterSpacing } = item;
    item.paddingX = Math.max(0, item.padX);
    item.paddingY = Math.max(0, item.padY);
    const preferredScale = Math.max(1, item.scale);
    const minimumScale = Math.max(1, Math.min(item.minScale, preferredScale));
    const effectiveLineSpacing = Math.max(0.1, item.lineSpacing);
    const widthLimit = w > 0 ? Math.max(0, w - item.paddingX * 2) : null;
    const heightLimit = h > 0 ? Math.max(0, h - item.paddingY * 2) : null;
    const activeWrap = widthLimit !== null ? item.wrap : 0;
    const safeLetterSpacing = Number.isFinite(letterSpacing) ? letterSpacing : 0;
    if (item.customFont && !item.fontEntry) item.fontEntry = ensureCustomFont(item.fontPath);
    item.fontLoaded = !!item.fontEntry && item.fontEntry.loaded;
    item.family = item.fontLoaded ? item.fontEntry.family : (item.customFont ? "sans-serif" : "monospace");

    const fontFor = (px) => `${Math.max(1, px)}px ${item.family}`;
    let font = "", letters = null;
    const setFont = (px) => {
      font = fontFor(px);
      letters = widths.get(font);
      if (!letters) {
        if (widths.size >= 64) widths.clear();
        widths.set(font, letters = new Map());
      }
    };
    const measureLine = (line) => {
      let width = 0, first = true;
      for (const letter of line) {
        if (!first) width += safeLetterSpacing;
        first = false;
        let letterWidth = letters.get(letter);
        if (letterWidth === undefined) {
          ctx.font = font;
          letterWidth = ctx.measureText(letter).width;
          if (letters.size >= 4096) letters.clear();
          letters.set(letter, letterWidth);
        }
        width += letterWidth;
      }
      return width;
    };

    const wrapParagraphChar = (paragraph, limit) => {
      if (!(limit > 0)) {
        return [paragraph];
      }
      const chars = Array.from(paragraph);
      const lines = [];
      let current = "";
      for (const ch of chars) {
        const candidate = current + ch;
        if (current && measureLine(candidate) > limit + 0.5) {
          lines.push(current);
          current = ch;
        } else {
          current = candidate;
        }
      }
      if (current.length || lines.length === 0) {
        lines.push(current);
      }
      return lines;
    };

    const wrapParagraphWord = (paragraph, limit) => {
      if (!(limit > 0)) {
        return [paragraph];
      }
      const trimmed = paragraph.trim();
      if (!trimmed.length) {
        return [""];
      }
      const words = trimmed.split(" ").filter((part) => part.length > 0);
      const lines = [];
      let current = "";
      for (const word of words) {
        const candidate = current ? `${current} ${word}` : word;
        if (!current || measureLine(candidate) <= limit + 0.5) {
          current = candidate;
          continue;
        }
        if (measureLine(word) > limit + 0.5) {
          if (current) {
            lines.push(current);
            current = "";
          }
          const fragments = wrapParagraphChar(word, limit);
          for (let index = 0; index < fragments.length - 1; index += 1) {
            lines.push(fragments[index]);
          }
          current = fragments[fragments.length - 1] || "";
        } else {
          lines.push(current);
          current = word;
        }
      }
      if (current.length || lines.length === 0) {
        lines.push(current);
      }
      return lines;
    };

    const layoutForScale = (px) => {
      setFont(px);
      const paragraphs = String(text).split("\n");
      const lines = [];
      for (const paragraph of paragraphs) {
        let wrapped;
        if (activeWrap === 1) {
          wrapped = wrapParagraphWord(paragraph, widthLimit);
        } else if (activeWrap === 2) {
          wrapped = wrapParagraphChar(paragraph, widthLimit);
        } else {
          wrapped = [paragraph];
        }
        for (const line of wrapped) {
          lines.push({ text: line, width: measureLine(line) });
        }
      }
      const lineHeight = Math.max(1, px * effectiveLineSpacing);
      const blockWidth = lines.reduce((maxWidth, line) => Math.max(maxWidth, line.width), 0);
      const blockHeight = lines.length > 0 ? px + lineHeight * (lines.length - 1) : 0;
      return { lines, lineHeight, blockWidth, blockHeight, px };
    };

    const fits = (layout) => {
      switch (item.textScale) {
        case 1:
          return (widthLimit === null || layout.blockWidth <= widthLimit + 0.5) &&
                 (heightLimit === null || layout.blockHeight <= heightLimit + 0.5);
        case 2:
          return widthLimit === null || layout.blockWidth <= widthLimit + 0.5;
        case 3:
          return heightLimit === null || layout.blockHeight <= heightLimit + 0.5;
        default:
          return true;
      }
    };

    let layout = layoutForScale(preferredScale);
    if (item.textScale !== 0 && (widthLimit !== null || heightLimit !== null) && !fits(layout)) {
      let low = minimumScale;
      let high = preferredScale;
      let bestLayout = layoutForScale(minimumScale);
      if (fits(bestLayout)) {
        for (let i = 0; i < 10; i += 1) {
          const mid = (low + high) * 0.5;
          const candidate = layoutForScale(mid);
          if (fits(candidate)) {
            bestLayout = candidate;
            low = mid;
          } else {
            high = mid;
          }
        }
      }
      layout = bestLayout;
    }

    const contentWidth = widthLimit !== null ? widthLimit : layout.blockWidth;
    const contentHeight = heightLimit !== null ? heightLimit : layout.blockHeight;
    const align = (mode, room) => Math.max(0, mode === 1 ? room * 0.5 : mode === 2 ? room : 0);
    item.offsetY = align(item.alignY, contentHeight - layout.blockHeight);
    item.lineHeight = layout.lineHeight;
    item.font = fontFor(layout.px);
    item.lines = layout.lines.map((line) => ({
      text: line.text,
      offset: align(item.alignX, contentWidth - line.width)
    }));

    // Text is cut off at the edges of its box. Clipping is slow, so do it only for
    // letters that reach them.
    ctx.font = item.font;
    item.clip = w > 0 && h > 0 && item.lines.some((line, index) => {
      const ink = ctx.measureText(line.text);
      const x = item.paddingX + line.offset;
      const y = item.paddingY + item.offsetY + item.lineHeight * index;
      return !(x - ink.actualBoundingBoxLeft >= 2 && x + ink.actualBoundingBoxRight <= w - 2 &&
        y - ink.actualBoundingBoxAscent >= 2 && y + ink.actualBoundingBoxDescent <= h - 2);
    });
  };
});

// Draw a list of commands made by web_canvas.rs, which has the same numbers for them.
EM_JS(void, neolove_js_draw_list, (const uint32_t* words, size_t count), {
  const state = Module.neoloveState;
  const ctx = Module.neoloveContext();
  if (!ctx) return;
  const u32 = HEAPU32, f32 = HEAPF32;
  const colors = state.colors || (state.colors = new Map());
  const images = state.images, texts = state.texts;

  // Setting a property of the context costs more than comparing with its last value.
  let color = -1, alpha = 1, smoothing = 0, font = "";
  const setColor = (value) => {
    color = value;
    let style = colors.get(value);
    if (style === undefined) {
      style = `rgba(${value & 255},${(value >>> 8) & 255},${(value >>> 16) & 255},${(value >>> 24) / 255})`;
      if (colors.size >= 4096) colors.clear();
      colors.set(value, style);
    }
    ctx.fillStyle = style;
  };
  const setAlpha = (value) => {
    alpha = value;
    ctx.globalAlpha = value;
  };
  // 0 = nearest, 1 = linear, 2 = smooth (browser's high-quality resampling).
  const setSmoothing = (value) => {
    smoothing = value;
    ctx.imageSmoothingEnabled = value !== 0;
    if (value !== 0) ctx.imageSmoothingQuality = value === 2 ? "high" : "low";
  };
  let rotated = false;
  const rotate = (angle, x, y) => {
    if (rotated) ctx.setTransform(1, 0, 0, 1, 0, 0);
    rotated = angle !== 0;
    if (!rotated) return;
    // One setTransform would be faster, but rounds differently in a few pixels.
    ctx.translate(x, y);
    ctx.rotate(angle);
    ctx.translate(-x, -y);
  };
  const reset = () => {
    color = -1;
    font = "";
    rotated = false;
    setAlpha(1);
    setSmoothing(0);
    ctx.textBaseline = "top";
    ctx.textAlign = "left";
  };
  reset();

  let i = words >>> 2;
  const end = i + count;
  while (i < end) {
    const kind = u32[i++];
    if (kind === 6) { // Image
      const image = images[u32[i]];
      const smooth = u32[i + 2], opacity = u32[i + 3] / 255;
      if (smooth !== smoothing) setSmoothing(smooth);
      if (opacity !== alpha) setAlpha(opacity);
      const angle = f32[i + 12];
      if (angle !== 0 || rotated) rotate(angle, f32[i + 13], f32[i + 14]);
      ctx.drawImage(image.canvas, f32[i + 4], f32[i + 5], f32[i + 6], f32[i + 7],
        f32[i + 8], f32[i + 9], f32[i + 10], f32[i + 11]);
      i += 15;
      continue;
    }
    if (kind === 1) { // Clip
      if (rotated) rotate(0, 0, 0);
      if (state.clipped) {
        ctx.restore();
        reset();
      }
      state.clipped = u32[i] !== 0;
      if (state.clipped) {
        const x = f32[i + 1], y = f32[i + 2];
        const left = Math.round(x), top = Math.round(y);
        ctx.save();
        ctx.beginPath();
        ctx.rect(left, top, Math.round(x + f32[i + 3]) - left, Math.round(y + f32[i + 4]) - top);
        ctx.clip();
      }
      i += 5;
      continue;
    }
    if (kind === 7) { // Text
      const text = texts[u32[i]];
      if (!text.family || (text.fontEntry && text.fontEntry.loaded !== text.fontLoaded)) {
        state.layoutText(ctx, text);
        font = "";
      }
      if (alpha !== 1) setAlpha(1);
      if (smoothing !== 0) setSmoothing(0);
      if (u32[i + 1] !== color) setColor(u32[i + 1]);
      if (text.font !== font) ctx.font = font = text.font;
      const x = f32[i + 2], y = f32[i + 3], angle = f32[i + 4];
      if (angle !== 0 || rotated) rotate(angle, f32[i + 5], f32[i + 6]);
      if (text.clip) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(x, y, text.w, text.h);
        ctx.clip();
      }
      const startY = y + text.paddingY + text.offsetY;
      for (let n = 0; n < text.lines.length; n++) {
        const line = text.lines[n];
        ctx.fillText(line.text, x + text.paddingX + line.offset, startY + text.lineHeight * n);
      }
      if (text.clip) ctx.restore();
      i += 7;
      continue;
    }

    const rgba = u32[i++];
    const turned = (kind === 2 || kind === 3) && f32[i + 4] !== 0;
    if (rotated || turned) rotate(turned ? f32[i + 4] : 0, f32[i + 5], f32[i + 6]);
    if (alpha !== 1) setAlpha(1);
    if (kind === 0) { // Clear
      if (rgba >>> 24 !== 255) ctx.clearRect(0, 0, Module.canvas.width, Module.canvas.height);
      setColor(rgba);
      ctx.fillRect(0, 0, Module.canvas.width, Module.canvas.height);
      continue;
    }
    if (rgba !== color) setColor(rgba);
    const x = f32[i], y = f32[i + 1], w = f32[i + 2];
    if (kind <= 3) { // Rectangle, or one with rounded corners
      const h = f32[i + 3];
      const radius = kind === 3 ? Math.max(0, Math.min(f32[i + 7], w / 2, h / 2)) : 0;
      if (w > 0 && h > 0 && rgba >>> 24) {
        if (radius) {
          ctx.beginPath();
          ctx.roundRect(x, y, w, h, radius);
          ctx.fill();
        } else {
          ctx.fillRect(x, y, w, h);
        }
      }
      i += kind === 3 ? 8 : 7;
    } else if (kind === 4) { // Triangle
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(w, f32[i + 3]);
      ctx.lineTo(f32[i + 4], f32[i + 5]);
      ctx.closePath();
      ctx.fill();
      i += 6;
    } else { // Circle
      if (w > 0) {
        ctx.beginPath();
        ctx.arc(x, y, w, 0, 2 * Math.PI);
        ctx.fill();
      }
      i += 3;
    }
  }
  if (rotated) rotate(0, 0, 0);
  if (alpha !== 1) setAlpha(1);
  if (smoothing !== 0) setSmoothing(0);
});

EM_JS(void, neolove_js_report_status, (const char* message, int is_error), {
  const text = UTF8ToString(message);
  const state = Module.neoloveState;
  if (state) {
    if (state.statusEl) {
      state.statusEl.textContent = text;
    }
    if (state.overlayEl) {
      state.overlayEl.dataset.state = is_error ? "error" : "info";
    }
  }
  if (is_error) {
    console.error(text);
  } else {
    console.log(text);
  }
});


EM_JS(int, neolove_js_http_start, (
  int request_id,
  const char* url_ptr,
  const char* method_ptr,
  const char* headers_json_ptr,
  const uint8_t* body_ptr,
  int body_len
), {
  const state = Module.neoloveState;
  if (!state) {
    return 0;
  }
  const http = state.http || (state.http = { queue: [], current: null });
  try {
    const url = UTF8ToString(url_ptr);
    const method = UTF8ToString(method_ptr || 0) || "GET";
    const headersJson = UTF8ToString(headers_json_ptr || 0) || "{}";
    const headers = JSON.parse(headersJson);
    const options = { method, headers };
    if (body_len > 0 && method !== "GET" && method !== "HEAD") {
      const body = new Uint8Array(body_len);
      body.set(HEAPU8.subarray(body_ptr, body_ptr + body_len));
      options.body = body;
    }
    fetch(url, options)
      .then((response) => response.text().then((body) => {
        const responseHeaders = {};
        response.headers.forEach((value, name) => { responseHeaders[name] = value; });
        http.queue.push({
          requestId: request_id,
          url: response.url || url,
          status: response.status,
          ok: 1,
          body,
          error: "",
          headers: JSON.stringify(responseHeaders)
        });
      }))
      .catch((error) => {
        http.queue.push({
          requestId: request_id,
          url,
          status: -1,
          ok: 0,
          body: "",
          error: String((error && error.message) || error || "fetch failed"),
          headers: "{}"
        });
      });
    return 1;
  } catch (error) {
    http.queue.push({
      requestId: request_id,
      url: "",
      status: -1,
      ok: 0,
      body: "",
      error: String((error && error.message) || error || "failed to start fetch"),
      headers: "{}"
    });
    return 1;
  }
});

EM_JS(int, neolove_js_http_poll, (int* request_id, int* status, int* ok), {
  const state = Module.neoloveState;
  const http = state && state.http;
  if (!http || !http.queue.length) {
    return 0;
  }
  const event = http.queue.shift();
  http.current = event;
  HEAP32[request_id >> 2] = event.requestId | 0;
  HEAP32[status >> 2] = event.status | 0;
  HEAP32[ok >> 2] = event.ok ? 1 : 0;
  return 1;
});

EM_JS(int, neolove_js_http_copy_field, (int field, char* buffer, int capacity), {
  const state = Module.neoloveState;
  const event = state && state.http && state.http.current;
  let value = "";
  if (event) {
    switch (field) {
      case 0: value = event.url || ""; break;
      case 1: value = event.body || ""; break;
      case 2: value = event.error || ""; break;
      case 3: value = event.headers || "{}"; break;
      default: value = ""; break;
    }
  }
  const required = lengthBytesUTF8(value) + 1;
  if (capacity <= 0 || required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

// Saves. A game without a package name is told apart by its address.
EM_JS(void, neolove_js_storage_bootstrap, (), {
  Module.neoloveStorageKey = (key) =>
    UTF8ToString(key).replace(/^neolove-save::/, () => `neolove-save:${location.pathname}:`);
  Module.neoloveStorageText = (value, buffer, capacity) => {
    const required = lengthBytesUTF8(value) + 1;
    if (required > capacity) {
      return -required;
    }
    stringToUTF8(value, buffer, capacity);
    return required - 1;
  };
});

EM_JS(int, neolove_js_storage_set, (const char* key, const char* value), {
  try {
    localStorage.setItem(Module.neoloveStorageKey(key), UTF8ToString(value));
    return 1;
  } catch (_error) {
    return 0;
  }
});

EM_JS(int, neolove_js_storage_remove, (const char* key), {
  try {
    const name = Module.neoloveStorageKey(key);
    if (localStorage.getItem(name) === null) {
      return 0;
    }
    localStorage.removeItem(name);
    return 1;
  } catch (_error) {
    return 0;
  }
});

EM_JS(int, neolove_js_storage_get, (const char* key, char* buffer, int capacity), {
  try {
    const value = localStorage.getItem(Module.neoloveStorageKey(key));
    return value === null ? 0 : Module.neoloveStorageText(value, buffer, capacity);
  } catch (_error) {
    return 0;
  }
});

EM_JS(int, neolove_js_storage_names, (const char* prefix_ptr, char* buffer, int capacity), {
  try {
    const prefix = Module.neoloveStorageKey(prefix_ptr);
    const names = Object.keys(localStorage)
      .filter((key) => key.startsWith(prefix))
      .map((key) => key.slice(prefix.length));
    return Module.neoloveStorageText(names.join("\n"), buffer, capacity);
  } catch (_error) {
    return 0;
  }
});

EM_JS(int, neolove_js_ws_open, (int id, const char* url_ptr), {
  const state = Module.neoloveState || (Module.neoloveState = {});
  const sockets = state.sockets || (state.sockets = { open: {}, queues: {}, current: null });
  const queue = sockets.queues[id] = [];
  try {
    const socket = new WebSocket(UTF8ToString(url_ptr));
    socket.binaryType = "arraybuffer";
    socket.onopen = () => queue.push({ kind: 1, binary: 0, data: new Uint8Array(0) });
    socket.onmessage = (event) => {
      const binary = typeof event.data !== "string";
      const data = binary ? new Uint8Array(event.data) : new TextEncoder().encode(event.data);
      queue.push({ kind: 2, binary: binary ? 1 : 0, data });
    };
    socket.onclose = (event) => {
      delete sockets.open[id];
      const reason = event.reason || (event.wasClean ? "" : "connection lost");
      queue.push({ kind: 3, binary: 0, data: new TextEncoder().encode(reason) });
    };
    sockets.open[id] = socket;
    return 1;
  } catch (error) {
    delete sockets.queues[id];
    return 0;
  }
});

EM_JS(int, neolove_js_ws_send, (int id, const uint8_t* data, int length, int binary), {
  const sockets = Module.neoloveState && Module.neoloveState.sockets;
  const socket = sockets && sockets.open[id];
  if (!socket || socket.readyState !== 1) return 0;
  const bytes = HEAPU8.slice(data, data + length);
  socket.send(binary ? bytes : new TextDecoder().decode(bytes));
  return 1;
});

EM_JS(void, neolove_js_ws_close, (int id), {
  const sockets = Module.neoloveState && Module.neoloveState.sockets;
  if (!sockets) return;
  const socket = sockets.open[id];
  delete sockets.open[id];
  delete sockets.queues[id];
  if (socket) {
    socket.onclose = null;
    try { socket.close(1000); } catch (error) {}
  }
});

EM_JS(int, neolove_js_ws_poll, (int id, int* kind, int* binary), {
  const sockets = Module.neoloveState && Module.neoloveState.sockets;
  const queue = sockets && sockets.queues[id];
  if (!queue || !queue.length) return -1;
  const event = queue.shift();
  if (event.kind === 3) delete sockets.queues[id];
  sockets.current = event;
  HEAP32[kind >> 2] = event.kind;
  HEAP32[binary >> 2] = event.binary;
  return event.data.length;
});

EM_JS(int, neolove_js_ws_copy, (uint8_t* buffer, int capacity), {
  const sockets = Module.neoloveState && Module.neoloveState.sockets;
  const event = sockets && sockets.current;
  if (!event) return 0;
  const length = Math.min(capacity, event.data.length);
  HEAPU8.set(event.data.subarray(0, length), buffer);
  return length;
});

EM_JS(void, neolove_js_debug_log, (const char* message), {
  console.warn("[NeoLOVE debug]", UTF8ToString(message));
});

EM_JS(void, neolove_js_mark_ready, (), {
  const state = Module.neoloveState;
  if (state) {
    if (state.statusEl) {
      state.statusEl.textContent = "";
    }
    if (state.overlayEl) {
      state.overlayEl.dataset.state = "ready";
    }
  }
});

EM_JS(int, neolove_js_audio_play, (
  int sound_id,
  const uint8_t* bytes,
  int bytes_len,
  int looped,
  float volume,
  int spatial,
  float x,
  float y
), {
  const state = Module.neoloveState;
  if (!state) {
    return 0;
  }
  try {
    Module.neoloveClearAudioError();
    const context = Module.neoloveEnsureAudioContext();
    Module.neoloveStopAudioInstance(sound_id);

    if (bytes_len <= 0) {
      throw new Error("sound has no encoded bytes");
    }

    const encodedBytes = new Uint8Array(bytes_len);
    encodedBytes.set(HEAPU8.subarray(bytes, bytes + bytes_len));

    const entry = {
      source: null,
      gain: null,
      panner: null,
      x: x,
      y: y,
      volume: Math.min(1, Math.max(0, volume)),
      stopped: false,
      started: false
    };
    const cleanupEntry = () => {
      const current = state.audio.active.get(sound_id);
      if (current !== entry) {
        return;
      }
      state.audio.active.delete(sound_id);
      try {
        if (entry.source) {
          entry.source.disconnect();
        }
      } catch (_error) {
      }
      try {
        if (entry.gain) {
          entry.gain.disconnect();
        }
      } catch (_error) {
      }
      try {
        if (entry.panner) {
          entry.panner.disconnect();
        }
      } catch (_error) {
      }
    };

    state.audio.active.set(sound_id, entry);
    const resumePromise = context.state === "running"
      ? Promise.resolve()
      : context.resume();
    const decodePromise = context.decodeAudioData(encodedBytes.buffer.slice(0));

    Promise.all([resumePromise, decodePromise])
      .then((results) => {
        const audioBuffer = results[1];
        if (entry.stopped) {
          cleanupEntry();
          return;
        }
        if (context.state !== "running") {
          throw new Error(`AudioContext state is '${context.state}' after resume`);
        }

        const gain = context.createGain();
        gain.gain.value = entry.volume;
        let output = gain;
        if (spatial) {
          const panner = context.createPanner();
          panner.panningModel = "HRTF";
          panner.distanceModel = "inverse";
          panner.refDistance = 1;
          panner.maxDistance = 10000;
          panner.rolloffFactor = 1;
          panner.positionX.value = entry.x;
          panner.positionY.value = entry.y;
          panner.positionZ.value = 0;
          gain.connect(panner);
          output = panner;
          entry.panner = panner;
        }
        output.connect(context.destination);

        const source = context.createBufferSource();
        source.buffer = audioBuffer;
        source.loop = !!looped;
        source.connect(gain);
        source.onended = () => {
          cleanupEntry();
        };

        entry.gain = gain;
        entry.source = source;
        source.start(0);
        entry.started = true;
      })
      .catch((error) => {
        cleanupEntry();
        Module.neoloveSetAudioError(error);
      });

    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_set_position, (int sound_id, float x, float y), {
  const state = Module.neoloveState;
  if (!state) return 0;
  try {
    const existing = state.audio.active.get(sound_id);
    if (!existing) return 0;
    existing.x = x;
    existing.y = y;
    if (existing.panner) {
      existing.panner.positionX.value = x;
      existing.panner.positionY.value = y;
    }
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_set_listener_position, (float x, float y), {
  try {
    const context = Module.neoloveEnsureAudioContext();
    const listener = context.listener;
    if (listener.positionX) {
      listener.positionX.value = x;
      listener.positionY.value = y;
      listener.positionZ.value = 0;
    } else if (listener.setPosition) {
      listener.setPosition(x, y, 0);
    }
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_play_spatial_3d, (
  int voice_id,
  const uint8_t* bytes,
  int bytes_len,
  int looped,
  float volume,
  float x,
  float y,
  float z,
  float min_distance,
  float max_distance,
  float rolloff,
  int distance_model
), {
  const state = Module.neoloveState;
  if (!state) return 0;
  try {
    Module.neoloveClearAudioError();
    const context = Module.neoloveEnsureAudioContext();
    Module.neoloveStopAudio3DInstance(voice_id);
    if (bytes_len <= 0) throw new Error("sound has no encoded bytes");

    const encodedBytes = new Uint8Array(bytes_len);
    encodedBytes.set(HEAPU8.subarray(bytes, bytes + bytes_len));
    const entry = {
      source: null,
      gain: null,
      panner: null,
      x, y, z,
      volume: Math.min(1, Math.max(0, volume)),
      minDistance: Math.max(0.001, min_distance),
      maxDistance: Math.max(Math.max(0.001, min_distance), max_distance),
      rolloff: Math.max(0, rolloff),
      distanceModel: distance_model,
      stopped: false
    };
    const cleanup = () => {
      if (state.audio.active3d.get(voice_id) !== entry) return;
      state.audio.active3d.delete(voice_id);
      try { if (entry.source) entry.source.disconnect(); } catch (_error) {}
      try { if (entry.gain) entry.gain.disconnect(); } catch (_error) {}
      try { if (entry.panner) entry.panner.disconnect(); } catch (_error) {}
    };
    state.audio.active3d.set(voice_id, entry);
    const resumed = context.state === "running" ? Promise.resolve() : context.resume();
    const decoded = context.decodeAudioData(encodedBytes.buffer.slice(0));
    Promise.all([resumed, decoded]).then((results) => {
      if (entry.stopped) {
        cleanup();
        return;
      }
      const gain = context.createGain();
      gain.gain.value = entry.volume;
      const panner = context.createPanner();
      panner.panningModel = "HRTF";
      panner.distanceModel = entry.distanceModel === 0
        ? "linear"
        : (entry.distanceModel === 2 ? "exponential" : "inverse");
      panner.refDistance = entry.minDistance;
      panner.maxDistance = entry.maxDistance;
      panner.rolloffFactor = entry.rolloff;
      panner.positionX.value = entry.x;
      panner.positionY.value = entry.y;
      panner.positionZ.value = entry.z;
      gain.connect(panner);
      panner.connect(context.destination);

      const source = context.createBufferSource();
      source.buffer = results[1];
      source.loop = !!looped;
      source.connect(gain);
      source.onended = cleanup;
      entry.gain = gain;
      entry.panner = panner;
      entry.source = source;
      source.start(0);
    }).catch((error) => {
      cleanup();
      Module.neoloveSetAudioError(error);
    });
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_update_spatial_3d, (
  int voice_id,
  float x,
  float y,
  float z,
  float volume,
  float min_distance,
  float max_distance,
  float rolloff,
  int distance_model
), {
  const state = Module.neoloveState;
  if (!state) return 0;
  try {
    const entry = state.audio.active3d.get(voice_id);
    if (!entry) return 0;
    entry.x = x;
    entry.y = y;
    entry.z = z;
    entry.volume = Math.min(1, Math.max(0, volume));
    entry.minDistance = Math.max(0.001, min_distance);
    entry.maxDistance = Math.max(entry.minDistance, max_distance);
    entry.rolloff = Math.max(0, rolloff);
    entry.distanceModel = distance_model;
    if (entry.gain) entry.gain.gain.value = entry.volume;
    if (entry.panner) {
      entry.panner.positionX.value = x;
      entry.panner.positionY.value = y;
      entry.panner.positionZ.value = z;
      entry.panner.distanceModel = distance_model === 0
        ? "linear"
        : (distance_model === 2 ? "exponential" : "inverse");
      entry.panner.refDistance = entry.minDistance;
      entry.panner.maxDistance = entry.maxDistance;
      entry.panner.rolloffFactor = entry.rolloff;
    }
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_stop_spatial_3d, (int voice_id), {
  try {
    Module.neoloveClearAudioError();
    Module.neoloveStopAudio3DInstance(voice_id);
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_set_listener_3d, (
  float x,
  float y,
  float z,
  float forward_x,
  float forward_y,
  float forward_z,
  float up_x,
  float up_y,
  float up_z
), {
  try {
    const listener = Module.neoloveEnsureAudioContext().listener;
    if (listener.positionX) {
      listener.positionX.value = x;
      listener.positionY.value = y;
      listener.positionZ.value = z;
      listener.forwardX.value = forward_x;
      listener.forwardY.value = forward_y;
      listener.forwardZ.value = forward_z;
      listener.upX.value = up_x;
      listener.upY.value = up_y;
      listener.upZ.value = up_z;
    } else {
      if (listener.setPosition) listener.setPosition(x, y, z);
      if (listener.setOrientation) {
        listener.setOrientation(forward_x, forward_y, forward_z, up_x, up_y, up_z);
      }
    }
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_stop, (int sound_id), {
  const state = Module.neoloveState;
  if (!state) {
    return 0;
  }
  try {
    Module.neoloveClearAudioError();
    Module.neoloveStopAudioInstance(sound_id);
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_audio_set_volume, (int sound_id, float volume), {
  const state = Module.neoloveState;
  if (!state) {
    return 0;
  }
  try {
    Module.neoloveClearAudioError();
    const existing = state.audio.active.get(sound_id);
    if (existing) {
      existing.volume = Math.min(1, Math.max(0, volume));
      if (existing.gain) {
        existing.gain.gain.value = existing.volume;
      }
    }
    return 1;
  } catch (error) {
    Module.neoloveSetAudioError(error);
    return 0;
  }
});

EM_JS(int, neolove_js_take_audio_error, (char* buffer, int capacity), {
  const state = Module.neoloveState;
  const value = state && state.audio ? state.audio.lastError : "";
  if (!value || capacity <= 0) {
    return 0;
  }
  state.audio.lastError = "";
  const required = lengthBytesUTF8(value) + 1;
  if (required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

EM_JS(int, neolove_js_media_enumerate, (int request_id, int kind), {
  const state = Module.neoloveState;
  const media = state && state.media;
  const devicesApi = navigator.mediaDevices;
  if (!media || !devicesApi || typeof devicesApi.enumerateDevices !== "function") {
    return 0;
  }
  devicesApi.enumerateDevices()
    .then((devices) => {
      if (media.cancelled.delete(request_id)) {
        return;
      }
      let audioPosition = 0;
      let videoPosition = 0;
      const result = [];
      for (const device of devices) {
        if (device.kind === "audioinput" && (kind === 0 || kind === 1)) {
          const rawId = device.deviceId || (audioPosition === 0 ? "default" : `anonymous-${audioPosition}`);
          result.push({
            id: `audio:${rawId}`,
            kind: "microphone",
            label: device.label || `Microphone ${audioPosition + 1}`,
            isDefault: rawId === "default" || audioPosition === 0
          });
          audioPosition += 1;
        } else if (device.kind === "videoinput" && (kind === 0 || kind === 2)) {
          const rawId = device.deviceId || (videoPosition === 0 ? "default" : `anonymous-${videoPosition}`);
          result.push({
            id: `camera:${rawId}`,
            kind: "camera",
            label: device.label || `Camera ${videoPosition + 1}`,
            isDefault: rawId === "default" || videoPosition === 0
          });
          videoPosition += 1;
        }
      }
      media.queue.push({
        requestId: request_id,
        eventKind: 0,
        ok: 1,
        streamId: -1,
        payload: JSON.stringify({ devices: result }),
        error: "",
        code: ""
      });
    })
    .catch((error) => {
      if (media.cancelled.delete(request_id)) {
        return;
      }
      const failure = Module.neoloveMediaError(error);
      media.queue.push({
        requestId: request_id,
        eventKind: 0,
        ok: 0,
        streamId: -1,
        payload: "",
        error: failure.message,
        code: failure.code
      });
    });
  return 1;
});

EM_JS(int, neolove_js_media_request, (int request_id, const char* constraints_json), {
  const state = Module.neoloveState;
  const media = state && state.media;
  const devicesApi = navigator.mediaDevices;
  if (!media || !devicesApi || typeof devicesApi.getUserMedia !== "function" || !window.isSecureContext) {
    return 0;
  }

  let requested;
  try {
    requested = JSON.parse(UTF8ToString(constraints_json));
  } catch (error) {
    const failure = Module.neoloveMediaError(error);
    media.queue.push({
      requestId: request_id,
      eventKind: 1,
      ok: 0,
      streamId: -1,
      payload: "",
      error: failure.message,
      code: "invalid_options"
    });
    return 1;
  }

  const normalizeDeviceId = (value, prefix) => {
    if (typeof value !== "string" || !value) {
      return null;
    }
    const raw = value.startsWith(prefix) ? value.slice(prefix.length) : value;
    if (!raw || raw === "default" || raw.startsWith("anonymous-")) {
      return null;
    }
    return { exact: raw };
  };
  const audioConstraints = (value) => {
    if (!value || value === false) {
      return false;
    }
    const out = {};
    const deviceId = normalizeDeviceId(value.deviceId, "audio:");
    if (deviceId) out.deviceId = deviceId;
    if (Number.isFinite(value.sampleRate)) out.sampleRate = { ideal: value.sampleRate };
    if (Number.isFinite(value.channels)) out.channelCount = { ideal: value.channels };
    if (typeof value.echoCancellation === "boolean") out.echoCancellation = value.echoCancellation;
    if (typeof value.noiseSuppression === "boolean") out.noiseSuppression = value.noiseSuppression;
    if (typeof value.autoGainControl === "boolean") out.autoGainControl = value.autoGainControl;
    return Object.keys(out).length ? out : true;
  };
  const videoConstraints = (value) => {
    if (!value || value === false) {
      return false;
    }
    const out = {};
    const deviceId = normalizeDeviceId(value.deviceId, "camera:");
    if (deviceId) out.deviceId = deviceId;
    if (Number.isFinite(value.width)) out.width = { ideal: value.width };
    if (Number.isFinite(value.height)) out.height = { ideal: value.height };
    if (Number.isFinite(value.frameRate)) out.frameRate = { ideal: value.frameRate };
    if (typeof value.facingMode === "string" && value.facingMode) out.facingMode = { ideal: value.facingMode };
    return Object.keys(out).length ? out : true;
  };
  const constraints = {
    audio: audioConstraints(requested.audio),
    video: videoConstraints(requested.video)
  };

  devicesApi.getUserMedia(constraints)
    .then(async (stream) => {
      if (media.cancelled.delete(request_id)) {
        stream.getTracks().forEach((track) => track.stop());
        return;
      }
      const streamId = media.nextStreamId++;
      const entry = {
        stream,
        audio: null,
        video: null,
        lastError: "",
        stopped: false
      };
      const markEnded = (kind) => {
        entry.lastError = `${kind} track ended`;
      };
      stream.getTracks().forEach((track) => {
        track.addEventListener("ended", () => markEnded(track.kind), { once: true });
      });

      try {
        const audioTrack = stream.getAudioTracks()[0] || null;
        if (audioTrack) {
          const context = Module.neoloveEnsureAudioContext();
          if (context.state === "suspended") {
            try { await context.resume(); } catch (_error) {}
          }
          const settings = typeof audioTrack.getSettings === "function" ? audioTrack.getSettings() : {};
          const source = context.createMediaStreamSource(new MediaStream([audioTrack]));
          const requestedChannels = Math.max(1, settings.channelCount || 1);
          const processor = context.createScriptProcessor(2048, requestedChannels, 1);
          const silence = context.createGain();
          silence.gain.value = 0;
          const audio = {
            source,
            processor,
            silence,
            chunks: [],
            offset: 0,
            available: 0,
            dropped: 0,
            sampleRate: context.sampleRate || settings.sampleRate || 48000,
            channels: Math.max(1, settings.channelCount || 1),
            maxSamples: 0
          };
          audio.maxSamples = audio.sampleRate * audio.channels * 5;
          processor.onaudioprocess = (event) => {
            const input = event.inputBuffer;
            if (!input || input.numberOfChannels <= 0 || input.length <= 0) {
              return;
            }
            const channels = input.numberOfChannels;
            const frames = input.length;
            const sampleRate = input.sampleRate || context.sampleRate || audio.sampleRate;
            // Never mix two channel layouts or sample rates in one Luau
            // chunk. Browsers can renegotiate a live input track.
            if (audio.channels !== channels || audio.sampleRate !== sampleRate) {
              audio.dropped += audio.available;
              audio.chunks.length = 0;
              audio.offset = 0;
              audio.available = 0;
            }
            audio.channels = channels;
            audio.sampleRate = sampleRate;
            audio.maxSamples = audio.sampleRate * channels * 5;
            const interleaved = new Float32Array(frames * channels);
            for (let channel = 0; channel < channels; channel += 1) {
              const data = input.getChannelData(channel);
              for (let frame = 0; frame < frames; frame += 1) {
                interleaved[frame * channels + channel] = data[frame];
              }
            }
            audio.chunks.push(interleaved);
            audio.available += interleaved.length;
            let overflow = Math.max(0, audio.available - audio.maxSamples);
            audio.dropped += overflow;
            while (overflow > 0 && audio.chunks.length) {
              const first = audio.chunks[0];
              const remaining = first.length - audio.offset;
              const remove = Math.min(overflow, remaining);
              audio.offset += remove;
              audio.available -= remove;
              overflow -= remove;
              if (audio.offset >= first.length) {
                audio.chunks.shift();
                audio.offset = 0;
              }
            }
          };
          source.connect(processor);
          processor.connect(silence);
          silence.connect(context.destination);
          entry.audio = audio;
        }

        const videoTrack = stream.getVideoTracks()[0] || null;
        if (videoTrack) {
          const settings = typeof videoTrack.getSettings === "function" ? videoTrack.getSettings() : {};
          const element = document.createElement("video");
          element.muted = true;
          element.playsInline = true;
          element.autoplay = true;
          element.srcObject = new MediaStream([videoTrack]);
          try { await element.play(); } catch (_error) {}
          const frameCanvas = document.createElement("canvas");
          const frameContext = frameCanvas.getContext("2d", { willReadFrequently: true });
          if (!frameContext) {
            throw new Error("browser could not create a camera frame canvas");
          }
          const video = {
            element,
            canvas: frameCanvas,
            context: frameContext,
            settings,
            currentPixels: null,
            currentWidth: 0,
            currentHeight: 0,
            currentTimestamp: 0,
            currentDropped: 0,
            lastTime: -1,
            producedFrames: 0,
            consumedFrames: 0
          };
          if (typeof element.requestVideoFrameCallback === "function") {
            const countFrame = () => {
              if (entry.stopped) {
                return;
              }
              video.producedFrames += 1;
              element.requestVideoFrameCallback(countFrame);
            };
            element.requestVideoFrameCallback(countFrame);
          }
          entry.video = video;
        }

        // Permission prompts, AudioContext resume, and video.play() all await.
        // A Lua cancellation may arrive during any of them, so check again
        // before publishing the stream and dispose every partially built node.
        if (media.cancelled.delete(request_id)) {
          Module.neoloveDisposeMediaEntry(entry);
          return;
        }
        media.streams.set(streamId, entry);
        media.stoppedErrors.delete(streamId);
        if (entry.audio) media.permissions.microphone = "granted";
        if (entry.video) media.permissions.camera = "granted";
        const audioPayload = entry.audio ? {
          sampleRate: entry.audio.sampleRate,
          channels: entry.audio.channels
        } : null;
        const videoSettings = entry.video ? entry.video.settings : null;
        const videoPayload = entry.video ? {
          width: Number(videoSettings.width || entry.video.element.videoWidth || 0),
          height: Number(videoSettings.height || entry.video.element.videoHeight || 0),
          frameRate: Number(videoSettings.frameRate || 0)
        } : null;
        media.queue.push({
          requestId: request_id,
          eventKind: 1,
          ok: 1,
          streamId,
          payload: JSON.stringify({ audio: audioPayload, video: videoPayload }),
          error: "",
          code: ""
        });
      } catch (error) {
        Module.neoloveDisposeMediaEntry(entry);
        const failure = Module.neoloveMediaError(error);
        media.queue.push({
          requestId: request_id,
          eventKind: 1,
          ok: 0,
          streamId: -1,
          payload: "",
          error: failure.message,
          code: failure.code
        });
      }
    })
    .catch((error) => {
      if (media.cancelled.delete(request_id)) {
        return;
      }
      const failure = Module.neoloveMediaError(error);
      if (constraints.audio && failure.code === "permission_denied") media.permissions.microphone = "denied";
      if (constraints.video && failure.code === "permission_denied") media.permissions.camera = "denied";
      media.queue.push({
        requestId: request_id,
        eventKind: 1,
        ok: 0,
        streamId: -1,
        payload: "",
        error: failure.message,
        code: failure.code
      });
    });
  return 1;
});

EM_JS(void, neolove_js_media_cancel, (int request_id), {
  const media = Module.neoloveState && Module.neoloveState.media;
  if (media) {
    media.cancelled.add(request_id);
  }
});

EM_JS(int, neolove_js_media_poll, (int* request_id, int* event_kind, int* ok, int* stream_id), {
  const media = Module.neoloveState && Module.neoloveState.media;
  if (!media || !media.queue.length) {
    return 0;
  }
  const event = media.queue.shift();
  media.current = event;
  HEAP32[request_id >> 2] = event.requestId | 0;
  HEAP32[event_kind >> 2] = event.eventKind | 0;
  HEAP32[ok >> 2] = event.ok ? 1 : 0;
  HEAP32[stream_id >> 2] = event.streamId | 0;
  return 1;
});

EM_JS(int, neolove_js_media_copy_event_field, (int field, char* buffer, int capacity), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const event = media && media.current;
  let value = "";
  if (event) {
    if (field === 0) value = event.payload || "";
    else if (field === 1) value = event.error || "";
    else if (field === 2) value = event.code || "";
  }
  const required = lengthBytesUTF8(value) + 1;
  if (capacity <= 0 || required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

EM_JS(int, neolove_js_media_permission, (int kind, char* buffer, int capacity), {
  const media = Module.neoloveState && Module.neoloveState.media;
  if (!media) {
    return 0;
  }
  const permissionName = kind === 1 ? "microphone" : kind === 2 ? "camera" : "";
  if (!permissionName) {
    return 0;
  }
  if (!navigator.mediaDevices || typeof navigator.mediaDevices.getUserMedia !== "function" || !window.isSecureContext) {
    media.permissions[permissionName] = "unavailable";
  } else if (!media.permissionQueries[permissionName]
      && navigator.permissions
      && typeof navigator.permissions.query === "function") {
    media.permissionQueries[permissionName] = true;
    try {
      navigator.permissions.query({ name: permissionName }).then((status) => {
        if (status && typeof status.state === "string") {
          media.permissions[permissionName] = status.state;
          status.onchange = () => { media.permissions[permissionName] = status.state; };
        }
      }).catch(() => {});
    } catch (_error) {
    }
  }
  const value = media.permissions[permissionName] || "prompt";
  const required = lengthBytesUTF8(value) + 1;
  if (capacity <= 0 || required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

EM_JS(int, neolove_js_media_supported, (int kind), {
  const supported = !!(window.isSecureContext
    && navigator.mediaDevices
    && typeof navigator.mediaDevices.getUserMedia === "function");
  return supported && (kind === 0 || kind === 1 || kind === 2) ? 1 : 0;
});

EM_JS(void, neolove_js_media_stop, (int stream_id), {
  if (Module.neoloveStopMediaStream) {
    Module.neoloveStopMediaStream(stream_id);
  }
});

EM_JS(void, neolove_js_media_stop_all, (), {
  const media = Module.neoloveState && Module.neoloveState.media;
  if (!media || !Module.neoloveStopMediaStream) {
    return;
  }
  Array.from(media.streams.keys()).forEach((id) => Module.neoloveStopMediaStream(id));
});

EM_JS(int, neolove_js_media_is_active, (int stream_id), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  return entry && entry.stream.active && entry.stream.getTracks().some((track) => track.readyState === "live") ? 1 : 0;
});

EM_JS(int, neolove_js_media_audio_info, (
  int stream_id,
  int* sample_rate,
  int* channels,
  int* available_samples,
  int* dropped_samples
), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  const audio = entry && entry.audio;
  if (!audio) {
    return 0;
  }
  HEAP32[sample_rate >> 2] = audio.sampleRate | 0;
  HEAP32[channels >> 2] = audio.channels | 0;
  HEAP32[available_samples >> 2] = audio.available | 0;
  HEAP32[dropped_samples >> 2] = audio.dropped | 0;
  return 1;
});

EM_JS(int, neolove_js_media_read_audio, (int stream_id, float* samples, int max_samples), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  const audio = entry && entry.audio;
  if (!audio || max_samples <= 0) {
    return 0;
  }
  const count = Math.min(max_samples, audio.available);
  let written = 0;
  while (written < count && audio.chunks.length) {
    const first = audio.chunks[0];
    const remaining = first.length - audio.offset;
    const copyCount = Math.min(count - written, remaining);
    HEAPF32.set(first.subarray(audio.offset, audio.offset + copyCount), (samples >> 2) + written);
    written += copyCount;
    audio.offset += copyCount;
    audio.available -= copyCount;
    if (audio.offset >= first.length) {
      audio.chunks.shift();
      audio.offset = 0;
    }
  }
  audio.dropped = 0;
  return written;
});

EM_JS(int, neolove_js_media_video_info, (
  int stream_id,
  int* width,
  int* height,
  double* timestamp,
  int* dropped_frames
), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  const video = entry && entry.video;
  if (!video) {
    return -1;
  }
  const element = video.element;
  const frameWidth = element.videoWidth | 0;
  const frameHeight = element.videoHeight | 0;
  if (element.readyState < 2 || frameWidth <= 0 || frameHeight <= 0 || element.currentTime === video.lastTime) {
    return 0;
  }
  try {
    video.lastTime = element.currentTime;
    if (video.canvas.width !== frameWidth || video.canvas.height !== frameHeight) {
      video.canvas.width = frameWidth;
      video.canvas.height = frameHeight;
    }
    video.context.drawImage(element, 0, 0, frameWidth, frameHeight);
    video.currentPixels = video.context.getImageData(0, 0, frameWidth, frameHeight).data;
    video.currentWidth = frameWidth;
    video.currentHeight = frameHeight;
    video.currentTimestamp = performance.now() / 1000.0;
    video.currentDropped = Math.max(0, video.producedFrames - video.consumedFrames - 1);
    video.consumedFrames = video.producedFrames;
    HEAP32[width >> 2] = frameWidth;
    HEAP32[height >> 2] = frameHeight;
    HEAPF64[timestamp >> 3] = video.currentTimestamp;
    HEAP32[dropped_frames >> 2] = video.currentDropped | 0;
    return video.currentPixels.length | 0;
  } catch (error) {
    entry.lastError = String((error && error.message) || error || "failed to read camera frame");
    return -2;
  }
});

EM_JS(int, neolove_js_media_copy_video, (int stream_id, uint8_t* pixels, int capacity), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  const video = entry && entry.video;
  if (!video || !video.currentPixels || capacity < video.currentPixels.length) {
    return 0;
  }
  HEAPU8.set(video.currentPixels, pixels);
  const written = video.currentPixels.length;
  video.currentPixels = null;
  return written;
});

EM_JS(int, neolove_js_media_copy_stream_error, (int stream_id, char* buffer, int capacity), {
  const media = Module.neoloveState && Module.neoloveState.media;
  const entry = media && media.streams.get(stream_id);
  const value = (entry && entry.lastError) || (media && media.stoppedErrors.get(stream_id)) || "";
  const required = lengthBytesUTF8(value) + 1;
  if (capacity <= 0 || required > capacity) {
    return -required;
  }
  stringToUTF8(value, buffer, capacity);
  return required - 1;
});

void neolove_web_bootstrap(void) {
  neolove_js_canvas_context();
  neolove_js_bootstrap();
}

double neolove_web_now_seconds(void) {
  return emscripten_get_now() / 1000.0;
}

int neolove_web_canvas_width(void) {
  return neolove_js_canvas_width();
}

int neolove_web_canvas_height(void) {
  return neolove_js_canvas_height();
}

double neolove_web_mouse_x(void) {
  return neolove_js_mouse_x();
}

double neolove_web_mouse_y(void) {
  return neolove_js_mouse_y();
}

double neolove_web_wheel_x(void) {
  return neolove_js_wheel_x();
}

double neolove_web_wheel_y(void) {
  return neolove_js_wheel_y();
}

void neolove_web_read_buttons(const char* key_names, uint8_t* states) {
  neolove_js_read_buttons(key_names, states);
}

int neolove_web_take_last_key(char* buffer, int capacity) {
  return neolove_js_take_last_key(buffer, capacity);
}

int neolove_web_take_char(char* buffer, int capacity) {
  return neolove_js_take_char(buffer, capacity);
}

void neolove_web_begin_frame(void) {
  neolove_js_begin_frame();
}

void neolove_web_present_rgba(const uint8_t* pixels, int width, int height) {
  neolove_js_present_rgba(pixels, width, height);
}

int neolove_web_capture_rgba(uint8_t* pixels, int width, int height) {
  return neolove_js_capture_rgba(pixels, width, height);
}

int neolove_web_draw_shader(
    uint32_t program_id,
    const char* fragment_source,
    const char* bindings_json,
    const float* uniforms,
    const float* vertices,
    int vertex_count,
    const void* textures,
    int antialiasing_mode,
    int depth_test,
    int half_resolution) {
  return neolove_js_draw_shader(
      program_id, fragment_source, bindings_json, uniforms, vertices, vertex_count, textures,
      antialiasing_mode, depth_test, half_resolution);
}

int neolove_web_can_draw_opaque_meshes(int antialiasing_mode) {
  return neolove_js_can_draw_opaque_meshes(antialiasing_mode);
}

void neolove_web_queue_shader(
  uint32_t program_id,
  const char* fragment_source,
  int antialiasing_mode,
  int depth_test,
  int half_resolution
) {
  neolove_js_draw_shader(
    program_id, fragment_source, NULL, NULL, NULL, -1, NULL,
    antialiasing_mode, depth_test, half_resolution
  );
}

void neolove_web_flush_shaders(void) {
  neolove_js_flush_shaders();
}

int neolove_web_take_redraw(void) {
  return neolove_js_take_redraw();
}

void neolove_web_set_image(
    uint32_t slot, const uint8_t* pixels, uint32_t width, uint32_t height, uint32_t tint) {
  neolove_js_set_image(slot, pixels, width, height, tint);
}

void neolove_web_free_images(const uint32_t* slots, size_t count) {
  neolove_js_free_images(slots, count);
}

void neolove_web_set_text(
    uint32_t slot, const char* text, const char* font_path, const float* numbers) {
  neolove_js_set_text(slot, text, font_path, numbers);
}

void neolove_web_free_texts(const uint32_t* slots, size_t count) {
  neolove_js_free_texts(slots, count);
}

void neolove_web_draw_list(const uint32_t* words, size_t count) {
  neolove_js_draw_list(words, count);
}

void neolove_web_report_status(const char* message) {
  neolove_js_report_status(message, 0);
}

void neolove_web_report_error(const char* message) {
  neolove_js_report_status(message, 1);
}

void neolove_web_debug_log(const char* message) {
  neolove_js_debug_log(message);
}

void neolove_web_mark_ready(void) {
  neolove_js_mark_ready();
}

int neolove_web_audio_play(
    int sound_id,
    const uint8_t* bytes,
    int bytes_len,
    int looped,
    float volume) {
  return neolove_js_audio_play(
      sound_id,
      bytes,
      bytes_len,
      looped,
      volume,
      0,
      0.0f,
      0.0f);
}

int neolove_web_audio_play_spatial(
    int sound_id,
    const uint8_t* bytes,
    int bytes_len,
    int looped,
    float volume,
    float x,
    float y) {
  return neolove_js_audio_play(
      sound_id, bytes, bytes_len, looped, volume, 1, x, y);
}

int neolove_web_audio_stop(int sound_id) {
  return neolove_js_audio_stop(sound_id);
}

int neolove_web_audio_set_volume(int sound_id, float volume) {
  return neolove_js_audio_set_volume(sound_id, volume);
}

int neolove_web_audio_set_position(int sound_id, float x, float y) {
  return neolove_js_audio_set_position(sound_id, x, y);
}

int neolove_web_audio_set_listener_position(float x, float y) {
  return neolove_js_audio_set_listener_position(x, y);
}

int neolove_web_audio_play_spatial_3d(
    int voice_id,
    const uint8_t* bytes,
    int bytes_len,
    int looped,
    float volume,
    float x,
    float y,
    float z,
    float min_distance,
    float max_distance,
    float rolloff,
    int distance_model) {
  return neolove_js_audio_play_spatial_3d(
      voice_id,
      bytes,
      bytes_len,
      looped,
      volume,
      x,
      y,
      z,
      min_distance,
      max_distance,
      rolloff,
      distance_model);
}

int neolove_web_audio_update_spatial_3d(
    int voice_id,
    float x,
    float y,
    float z,
    float volume,
    float min_distance,
    float max_distance,
    float rolloff,
    int distance_model) {
  return neolove_js_audio_update_spatial_3d(
      voice_id,
      x,
      y,
      z,
      volume,
      min_distance,
      max_distance,
      rolloff,
      distance_model);
}

int neolove_web_audio_stop_spatial_3d(int voice_id) {
  return neolove_js_audio_stop_spatial_3d(voice_id);
}

int neolove_web_audio_set_listener_3d(
    float x,
    float y,
    float z,
    float forward_x,
    float forward_y,
    float forward_z,
    float up_x,
    float up_y,
    float up_z) {
  return neolove_js_audio_set_listener_3d(
      x,
      y,
      z,
      forward_x,
      forward_y,
      forward_z,
      up_x,
      up_y,
      up_z);
}

int neolove_web_take_audio_error(char* buffer, int capacity) {
  return neolove_js_take_audio_error(buffer, capacity);
}

int neolove_web_http_start(
    int request_id,
    const char* url,
    const char* method,
    const char* headers_json,
    const uint8_t* body,
    int body_len) {
  return neolove_js_http_start(request_id, url, method, headers_json, body, body_len);
}

int neolove_web_http_poll(int* request_id, int* status, int* ok) {
  return neolove_js_http_poll(request_id, status, ok);
}

int neolove_web_http_copy_field(int field, char* buffer, int capacity) {
  return neolove_js_http_copy_field(field, buffer, capacity);
}

int neolove_web_storage_set(const char* key, const char* value) {
  neolove_js_storage_bootstrap();
  return neolove_js_storage_set(key, value);
}

int neolove_web_storage_remove(const char* key) {
  neolove_js_storage_bootstrap();
  return neolove_js_storage_remove(key);
}

int neolove_web_storage_get(const char* key, char* buffer, int capacity) {
  neolove_js_storage_bootstrap();
  return neolove_js_storage_get(key, buffer, capacity);
}

int neolove_web_storage_names(const char* prefix, char* buffer, int capacity) {
  neolove_js_storage_bootstrap();
  return neolove_js_storage_names(prefix, buffer, capacity);
}

int neolove_web_ws_open(int id, const char* url) { return neolove_js_ws_open(id, url); }
int neolove_web_ws_send(int id, const uint8_t* data, int length, int binary) {
  return neolove_js_ws_send(id, data, length, binary);
}
void neolove_web_ws_close(int id) { neolove_js_ws_close(id); }
int neolove_web_ws_poll(int id, int* kind, int* binary) { return neolove_js_ws_poll(id, kind, binary); }
int neolove_web_ws_copy(uint8_t* buffer, int capacity) { return neolove_js_ws_copy(buffer, capacity); }

int neolove_web_media_enumerate(int request_id, int kind) {
  return neolove_js_media_enumerate(request_id, kind);
}

int neolove_web_media_request(int request_id, const char* constraints_json) {
  return neolove_js_media_request(request_id, constraints_json);
}

void neolove_web_media_cancel(int request_id) {
  neolove_js_media_cancel(request_id);
}

int neolove_web_media_poll(int* request_id, int* event_kind, int* ok, int* stream_id) {
  return neolove_js_media_poll(request_id, event_kind, ok, stream_id);
}

int neolove_web_media_copy_event_field(int field, char* buffer, int capacity) {
  return neolove_js_media_copy_event_field(field, buffer, capacity);
}

int neolove_web_media_permission(int kind, char* buffer, int capacity) {
  return neolove_js_media_permission(kind, buffer, capacity);
}

int neolove_web_media_supported(int kind) {
  return neolove_js_media_supported(kind);
}

void neolove_web_media_stop(int stream_id) {
  neolove_js_media_stop(stream_id);
}

void neolove_web_media_stop_all(void) {
  neolove_js_media_stop_all();
}

int neolove_web_media_is_active(int stream_id) {
  return neolove_js_media_is_active(stream_id);
}

int neolove_web_media_audio_info(
    int stream_id,
    int* sample_rate,
    int* channels,
    int* available_samples,
    int* dropped_samples) {
  return neolove_js_media_audio_info(
      stream_id, sample_rate, channels, available_samples, dropped_samples);
}

int neolove_web_media_read_audio(int stream_id, float* samples, int max_samples) {
  return neolove_js_media_read_audio(stream_id, samples, max_samples);
}

int neolove_web_media_video_info(
    int stream_id,
    int* width,
    int* height,
    double* timestamp,
    int* dropped_frames) {
  return neolove_js_media_video_info(stream_id, width, height, timestamp, dropped_frames);
}

int neolove_web_media_copy_video(int stream_id, uint8_t* pixels, int capacity) {
  return neolove_js_media_copy_video(stream_id, pixels, capacity);
}

int neolove_web_media_copy_stream_error(int stream_id, char* buffer, int capacity) {
  return neolove_js_media_copy_stream_error(stream_id, buffer, capacity);
}
