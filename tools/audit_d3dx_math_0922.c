/* Optional x86 Windows math oracle. Never loads or launches the game. */
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <wchar.h>
#include <xmmintrin.h>
#if !defined(_M_IX86)
#error Build this optional oracle with the x86 MSVC toolchain.
#endif
typedef struct { float v[3]; } V3;
typedef struct { float v[4]; } Q4;
typedef struct { float v[16]; } M4;
typedef V3 * (__stdcall *Transform)(V3 *,const V3 *,const M4 *);
typedef Q4 * (__stdcall *TransformPoint)(Q4 *,const V3 *,const M4 *);
typedef V3 * (__stdcall *Normalize)(V3 *,const V3 *);
typedef Q4 * (__stdcall *Axis)(Q4 *,const V3 *,float);
typedef M4 * (__stdcall *Matrix)(M4 *,const Q4 *);
typedef M4 * (__stdcall *Scaling)(M4 *,float,float,float);
typedef M4 * (__stdcall *Inverse)(M4 *,float *,const M4 *);
#pragma warning(disable:4191)
int main(int argc,char **argv) {
    wchar_t path[MAX_PATH];
    HMODULE dll;
    HMODULE crt = NULL;
    FARPROC transcendental[3] = {NULL,NULL,NULL};
    Transform transform;
    TransformPoint point;
    Normalize normalize;
    Axis axis;
    Matrix matrix;
    Scaling scaling;
    Inverse inverse;
    M4 scaled;
    const char *names[] = {"D3DXVec3TransformNormal","D3DXVec3Normalize","D3DXQuaternionRotationAxis","D3DXMatrixRotationQuaternion"};
    unsigned op,i,count,word;
    float input[19],output[16];
    unsigned short cw;
    unsigned length=GetSystemWow64DirectoryW(path,MAX_PATH);
    if (!length || length>=MAX_PATH || wcscat_s(path,MAX_PATH,L"\\d3dx9_43.dll")) return 2;
    dll = LoadLibraryExW(path,NULL,LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) return 3;
    transform = (Transform)GetProcAddress(dll,names[0]);
    point = (TransformPoint)GetProcAddress(dll,"D3DXVec3Transform");
    normalize = (Normalize)GetProcAddress(dll,names[1]);
    axis = (Axis)GetProcAddress(dll,names[2]);
    matrix = (Matrix)GetProcAddress(dll,names[3]);
    scaling = (Scaling)GetProcAddress(dll,"D3DXMatrixScaling");
    inverse = (Inverse)GetProcAddress(dll,"D3DXMatrixInverse");
    if (!transform || !point || !normalize || !axis || !matrix || !scaling || !inverse) return 4;
    if (argc==2 && !strcmp(argv[1],"--transform-info")) {
        V3 v={{1,0,0}};
        Q4 q;
        M4 m={{1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1}};
        const unsigned char *entry=(const unsigned char *)GetProcAddress(dll,"D3DXVec3Transform");
        uintptr_t target=(uintptr_t)entry;
        point(&q,&v,&m);
        if (entry[0]==0xff && entry[1]==0x25) target=**(uintptr_t const * const *)(entry+2);
        printf("D3DXVec3Transform %x %x\n",(unsigned)((uintptr_t)entry-(uintptr_t)dll),(unsigned)(target-(uintptr_t)dll));
        FreeLibrary(dll); return 0;
    }
    if (argc==2 && !strcmp(argv[1],"--inverse-info")) {
        const char *matrix_names[] = {"D3DXMatrixScaling","D3DXMatrixInverse"};
        scaling(&scaled,1,1,1);
        inverse(&scaled,NULL,&scaled);
        for (i=0;i<2;i++) {
            const unsigned char *entry=(const unsigned char *)GetProcAddress(dll,matrix_names[i]);
            uintptr_t target=(uintptr_t)entry;
            if (entry[0]==0xff && entry[1]==0x25) target=**(uintptr_t const * const *)(entry+2);
            printf("%s %x %x\n",matrix_names[i],(unsigned)((uintptr_t)entry-(uintptr_t)dll),(unsigned)(target-(uintptr_t)dll));
        }
        FreeLibrary(dll); return 0;
    }
    if (argc==2 && !strcmp(argv[1],"--info")) {
        V3 v={{1,0,0}};
        Q4 q={{0,0,0,1}};
        M4 m={{1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1}};
        transform(&v,&v,&m);normalize(&v,&v);axis(&q,&v,0);matrix(&m,&q);
        __asm fnstcw cw
        printf("fpcw %u\n",cw);
        printf("mxcsr_control %u\n",_mm_getcsr() & ~0x3fu);
        for (i=0;i<4;i++) {
            const unsigned char *entry=(const unsigned char *)GetProcAddress(dll,names[i]);
            uintptr_t target=(uintptr_t)entry;
            if (entry[0]==0xff && entry[1]==0x25) target=**(uintptr_t const * const *)(entry+2);
            printf("%s %x %x\n",names[i],(unsigned)((uintptr_t)entry-(uintptr_t)dll),(unsigned)(target-(uintptr_t)dll));
        }
        FreeLibrary(dll); return 0;
    }
    while (scanf_s("%u",&op)==1) {
        count = op>=6?1:op==0 || op==4?19:op==1 || op==5?3:4;
        if (op>8) return 5;
        for (i=0;i<count;i++) {
            if (scanf_s("%u",&word)!=1) return 6;
            memcpy(&input[i],&word,4);
        }
        if (op==0) { transform((V3 *)output,(V3 *)input,(M4 *)(input+3));count=3; }
        else if (op==1) { normalize((V3 *)output,(V3 *)input);count=3; }
        else if (op==2) { axis((Q4 *)output,(V3 *)input,input[3]);count=4; }
        else if (op==3) { matrix((M4 *)output,(Q4 *)input);count=16; }
        else if (op==5) {
            /* Inertia setup: scaling, then inverse without a determinant output. */
            scaling(&scaled,input[0],input[1],input[2]);
            if (!inverse((M4 *)output,NULL,&scaled)) return 7;
            count=16;
        }
        else if (op>=6) {
            /* #1513 imports this XMM0-in/XMM0-out CRT entry, not C acos. */
            float argument=input[0], result;
            FARPROC function;
            const char *math_names[]={"__libm_sse2_acosf","__libm_sse2_asinf","__libm_sse2_tanf"};
            if (!crt) {
                length=GetSystemWow64DirectoryW(path,MAX_PATH);
                if (!length || length>=MAX_PATH || wcscat_s(path,MAX_PATH,L"\\ucrtbase.dll")) return 8;
                crt=LoadLibraryExW(path,NULL,LOAD_LIBRARY_SEARCH_SYSTEM32);
                if (!crt) return 9;
            }
            if (!transcendental[op-6]) transcendental[op-6]=GetProcAddress(crt,math_names[op-6]);
            function=transcendental[op-6];
            if (!function) return 10;
            __asm { movss xmm0,argument }
            __asm { call function }
            __asm { movss result,xmm0 }
            output[0]=result;count=1;
        }
        else { point((Q4 *)output,(V3 *)input,(M4 *)(input+3));count=4; }
        for (i=0;i<count;i++) { memcpy(&word,&output[i],4);printf(i?" %u":"%u",word); }
        putchar('\n');
        fflush(stdout);
    }
    if (crt) FreeLibrary(crt);
    FreeLibrary(dll); return 0;
}
