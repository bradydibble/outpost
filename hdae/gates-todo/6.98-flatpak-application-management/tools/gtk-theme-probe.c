#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
int main(void) {
 void *gtk = dlopen("libgtk-3.so.0", RTLD_NOW);
 if (!gtk) { puts(dlerror()); return 2; }
 int (*init)(int*, char***) = dlsym(gtk,"gtk_init_check");
 if (!init(NULL,NULL)) return 3;
 void *(*named)(const char*, const char*) = dlsym(gtk,"gtk_css_provider_get_named");
 char *(*serialize)(void*) = dlsym(gtk,"gtk_css_provider_to_string");
 if (!named || !serialize) return 4;
 void *provider = named("Outpost-Workspace-1",NULL);
 char *css = serialize(provider);
 puts(css);
 return 0;
}
