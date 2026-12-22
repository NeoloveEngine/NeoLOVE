// Standalone feasibility benchmark, not an engine backend.
// Build/run with benchmark_python_embedding.py on systems with CPython headers.
#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>

static double now_ms(void) {
    struct timespec time;
    if (clock_gettime(CLOCK_MONOTONIC, &time) != 0) {
        perror("clock_gettime");
        exit(1);
    }
    return time.tv_sec * 1000.0 + time.tv_nsec / 1000000.0;
}
static PyObject *step(PyObject *self, PyObject *arg) {
    (void)self;
    long value = PyLong_AsLong(arg);
    if (value == -1 && PyErr_Occurred()) return NULL;
    if (value == LONG_MAX) return PyErr_Format(PyExc_OverflowError, "step overflow");
    return PyLong_FromLong(value + 1);
}
static PyObject *nested(PyObject *self, PyObject *callback) {
    (void)self;
    return PyObject_CallNoArgs(callback);
}
static PyMethodDef methods[] = {
    {"step", step, METH_O, NULL},
    {"nested", nested, METH_O, NULL},
    {NULL, NULL, 0, NULL}
};
static struct PyModuleDef module = {
    PyModuleDef_HEAD_INIT, "embedded_probe", NULL, -1, methods,
    NULL, NULL, NULL, NULL
};
static PyObject *init_probe(void) { return PyModule_Create(&module); }

static int check_callback(PyObject *callback, PyObject *entity, PyObject *state) {
    // Include argument/result conversion in the timed region.
    PyObject *dt = PyFloat_FromDouble(0.25);
    if (!dt) return -1;
    PyObject *args[] = {entity, state, dt};
    PyObject *result = PyObject_Vectorcall(callback, args, 3, NULL);
    Py_DECREF(dt);
    if (!result) return -1;
    double value = PyFloat_AsDouble(result);
    Py_DECREF(result);
    if (PyErr_Occurred()) return -1;
    if (value != 0.5) {
        PyErr_SetString(PyExc_AssertionError, "incorrect callback result");
        return -1;
    }
    return 0;
}
int main(int argc, char **argv) {
    (void)argc;
    if (PyImport_AppendInittab("embedded_probe", init_probe) < 0) return 1;
    PyConfig config;
    PyConfig_InitPythonConfig(&config);
    config.install_signal_handlers = 0;
    PyStatus status = PyConfig_SetBytesString(&config, &config.program_name, argv[0]);
    if (!PyStatus_Exception(status)) status = Py_InitializeFromConfig(&config);
    PyConfig_Clear(&config);
    if (PyStatus_Exception(status)) Py_ExitStatusException(status);
    int failed = 0;
    PyObject *globals = PyDict_New();
    PyObject *entity = PyCapsule_New((void *)(uintptr_t)1, "probe.entity", NULL);
    PyObject *state = PyCapsule_New((void *)(uintptr_t)2, "probe.state", NULL);
    PyObject *setup = NULL;
    if (!globals || !entity || !state) goto error;
    if (PyDict_SetItemString(globals, "__builtins__", PyEval_GetBuiltins()) < 0) goto error;
    setup = PyRun_String(
        "from embedded_probe import step, nested\n"
        "import json\n"
        "def native_calls():\n"
        "    total = 0\n"
        "    for i in range(10000): total += step(i)\n"
        "    assert total == 50005000\n"
        "def update(entity, state, dt): return dt * 2\n"
        "def json_update(packet):\n"
        "    op, entity, state, dt = json.loads(packet)\n"
        "    return json.dumps(update(entity, state, dt))\n"
        "assert nested(lambda: step(41)) == 42\n"
        "try: nested(lambda: step('bad'))\n"
        "except TypeError: pass\n"
        "else: raise AssertionError('nested exception lost')\n",
        Py_file_input, globals, globals);
    if (!setup) goto error;
    Py_CLEAR(setup);
    PyObject *calls = PyDict_GetItemString(globals, "native_calls");
    PyObject *callback = PyDict_GetItemString(globals, "update");
    PyObject *json_callback = PyDict_GetItemString(globals, "json_update");
    if (!calls || !callback || !json_callback) goto error;
    for (int i = 0; i < 1000; ++i) {
        if (check_callback(callback, entity, state) < 0) goto error;
    }
    setup = PyObject_CallNoArgs(calls);
    if (!setup) goto error;
    Py_CLEAR(setup);
    printf("{\"python_version\":\"%s\",\"trials\":[", PY_VERSION);
    for (int trial = 0; trial < 5; ++trial) {
        double start = now_ms();
        setup = PyObject_CallNoArgs(calls);
        if (!setup) goto error;
        Py_CLEAR(setup);
        double native_ms = now_ms() - start;
        start = now_ms();
        for (int i = 0; i < 2000; ++i) {
            if (check_callback(callback, entity, state) < 0) goto error;
        }
        double callbacks_ms = now_ms() - start;
        // A migration that retains JSON has a different ceiling. Include
        // packet allocation and Python JSON encode/decode, but no pipe I/O.
        start = now_ms();
        for (int i = 0; i < 2000; ++i) {
            PyObject *packet = PyUnicode_FromString("[\"callback\",1,2,0.25]");
            if (!packet) goto error;
            setup = PyObject_CallOneArg(json_callback, packet);
            Py_DECREF(packet);
            if (!setup) goto error;
            if (PyUnicode_CompareWithASCIIString(setup, "0.5") != 0) {
                PyErr_SetString(PyExc_AssertionError, "incorrect JSON callback result");
                goto error;
            }
            Py_CLEAR(setup);
        }
        printf("%s{\"native_calls_ms\":%.6f,\"callbacks_ms\":%.6f,\"json_callbacks_ms\":%.6f}",
               trial ? "," : "", native_ms, callbacks_ms, now_ms() - start);
    }
    puts("]}");
    goto cleanup;
error:
    if (PyErr_Occurred()) PyErr_Print();
    failed = 1;
cleanup:
    Py_XDECREF(setup);
    Py_XDECREF(entity);
    Py_XDECREF(state);
    Py_XDECREF(globals);
    if (Py_FinalizeEx() < 0) failed = 1;
    return failed;
}
