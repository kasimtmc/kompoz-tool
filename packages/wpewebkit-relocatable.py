#!/usr/bin/env python3
"""WPE WebKit made relocatable: its library finds its helper processes (WPEWebProcess, WPENetworkProcess, …) and its
injected bundle beside itself — `<libdir>/../libexec/wpe-webkit-2.0/` and `<libdir>/wpe-webkit-2.0/injected-bundle/`,
the installed layout, wherever the package is unpacked — before the paths compiled in (the build's prefix, which
isn't where a prebuilt package lives). Each place is matched exactly; a source that doesn't match fails the build.

  wpewebkit-relocatable.py <WebKit source dir>
"""

import sys

src = sys.argv[1]

PROCESS = "Source/WebKit/Shared/glib/ProcessExecutablePathGLib.cpp"
PROCESS_OLD = (
    "    return FileSystem::pathByAppendingComponent("
    "FileSystem::stringFromFileSystemRepresentation(PKGLIBEXECDIR), processName);\n"
)
PROCESS_NEW = """    // (kompoz-tool's prebuilt package: beside the library first, then where the build installed it)
    {
        Dl_info kompozInfo;
        if (dladdr(reinterpret_cast<void*>(&findWebKitProcess), &kompozInfo) && kompozInfo.dli_fname) {
            char* kompozDirectory = g_path_get_dirname(kompozInfo.dli_fname);
            char* kompozPath = g_build_filename(kompozDirectory, "..", "libexec", "wpe-webkit-2.0", processName.characters(), nullptr);
            bool kompozFound = g_file_test(kompozPath, G_FILE_TEST_IS_EXECUTABLE);
            String kompozResult = kompozFound ? FileSystem::stringFromFileSystemRepresentation(kompozPath) : String();
            g_free(kompozPath);
            g_free(kompozDirectory);
            if (kompozFound)
                return kompozResult;
        }
    }
""" + PROCESS_OLD

BUNDLE = "Source/WebKit/UIProcess/API/glib/WebKitWebContext.cpp"
BUNDLE_OLD = (
    "    static const char* injectedBundlePath = PKGLIBDIR G_DIR_SEPARATOR_S \"injected-bundle\" G_DIR_SEPARATOR_S;\n"
    "    return injectedBundlePath;\n"
)
BUNDLE_NEW = """    // (kompoz-tool's prebuilt package: beside the library first, then where the build installed it)
    static char* kompozBundlePath = nullptr;
    if (!kompozBundlePath) {
        Dl_info kompozInfo;
        if (dladdr(reinterpret_cast<void*>(&injectedBundleDirectory), &kompozInfo) && kompozInfo.dli_fname) {
            char* kompozDirectory = g_path_get_dirname(kompozInfo.dli_fname);
            char* kompozPath = g_strconcat(kompozDirectory, "/wpe-webkit-2.0/injected-bundle/", nullptr);
            g_free(kompozDirectory);
            if (g_file_test(kompozPath, G_FILE_TEST_IS_DIR))
                kompozBundlePath = kompozPath;
            else
                g_free(kompozPath);
        }
        if (!kompozBundlePath)
            kompozBundlePath = g_strdup(PKGLIBDIR G_DIR_SEPARATOR_S "injected-bundle" G_DIR_SEPARATOR_S);
    }
    return kompozBundlePath;
"""


def patch(path, old, new):
    full = f"{src}/{path}"
    text = open(full).read()
    if text.count(old) != 1:
        sys.exit(f"wpewebkit-relocatable: {path}: the place to patch isn't there once")
    text = text.replace(old, new)
    first = text.index('#include "config.h"\n') + len('#include "config.h"\n')
    text = text[:first] + "#include <dlfcn.h>\n" + text[first:]
    open(full, "w").write(text)
    print(f"wpewebkit-relocatable: {path} patched")


patch(PROCESS, PROCESS_OLD, PROCESS_NEW)
patch(BUNDLE, BUNDLE_OLD, BUNDLE_NEW)
