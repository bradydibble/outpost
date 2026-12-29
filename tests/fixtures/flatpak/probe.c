/* Minimal real Flatpak payload: persist/read a version marker in app data. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <sys/prctl.h>
#ifndef VERSION
#define VERSION "v1"
#endif
int main(int argc, char **argv) {
    if (argc == 4 && !strcmp(argv[1], "home-io")) {
        if (getuid() != 1000 || geteuid() != 1000 || prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) != 1) return 10;
        if (access("/dev/fuse", F_OK) == 0 || access("/.flatpak-info", F_OK) != 0) return 11;
        char path[4096], renamed[4096];
        if (snprintf(path, sizeof(path), "%s/from-app.txt", argv[2]) >= (int)sizeof(path) ||
            snprintf(renamed, sizeof(renamed), "%s/renamed.txt", argv[2]) >= (int)sizeof(renamed)) return 12;
        if (mkdir(argv[2], 0700)) return 13;
        FILE *f = fopen(path, "w"); if (!f) return 14;
        if (fprintf(f, "%s\n", argv[3]) < 0 || fclose(f)) return 15;
        if (rename(path, renamed)) return 16;
        f = fopen(renamed, "r"); if (!f) return 17;
        char value[128]; if (!fgets(value, sizeof(value), f)) { fclose(f); return 18; }
        fclose(f); value[strcspn(value, "\n")] = 0;
        if (strcmp(value, argv[3])) return 19;
        if (unlink(renamed) || rmdir(argv[2])) return 20;
        printf("PASS home create/write/rename/read/delete uid=1000 NoNewPrivs=1 token=%s\n", argv[3]);
        return 0;
    }
    if (argc == 3 && !strcmp(argv[1], "read")) {
        char contents[256];
        FILE *f = fopen(argv[2], "r");
        if (!f) { perror("read document"); return 5; }
        if (!fgets(contents, sizeof(contents), f)) { fclose(f); return 6; }
        fclose(f); printf("document=%s", contents); return 0;
    }
    const char *data = getenv("XDG_DATA_HOME");
    if (!data) return 2;
    char path[4096];
    int n = snprintf(path, sizeof(path), "%s/proof.txt", data);
    if (n < 0 || (size_t)n >= sizeof(path)) return 2;
    if (argc > 1 && !strcmp(argv[1], "write")) {
        mkdir(data, 0700);
        FILE *f = fopen(path, "w"); if (!f) { perror("write"); return 3; }
        fprintf(f, "%s\n", VERSION); if (fclose(f)) return 3;
    }
    char marker[64] = "absent";
    FILE *f = fopen(path, "r");
    if (f) { if (!fgets(marker, sizeof(marker), f)) return 4; fclose(f); marker[strcspn(marker, "\n")] = 0; }
    printf("version=%s marker=%s uid=%u\n", VERSION, marker, (unsigned)getuid());
    return 0;
}
