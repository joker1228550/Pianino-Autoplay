/* Installed-SDK ABI metadata only: no DbgHelp APIs or target process calls. */
#include <windows.h>
#include <dbghelp.h>
#include <stddef.h>
#include <stdio.h>
int main(void) {
    printf("{");
    printf("\"DBHHEADER_PDBGUID.constant\":%u,", (unsigned)DBHHEADER_PDBGUID);
    printf("\"pointer.sizeof\":%zu,", sizeof(void *));
    printf("\"GUID.sizeof\":%zu,", sizeof(GUID));
    printf("\"DWORD.sizeof\":%zu,", sizeof(DWORD));
    printf("\"BOOL.sizeof\":%zu,", sizeof(BOOL));
    printf("\"WCHAR.sizeof\":%zu,", sizeof(WCHAR));
    printf("\"IMAGEHLP_MODULEW64.sizeof\":%zu,", sizeof(IMAGEHLP_MODULEW64));
    printf("\"IMAGEHLP_MODULEW64.SizeOfStruct.offset\":%zu,\"IMAGEHLP_MODULEW64.SizeOfStruct.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, SizeOfStruct), sizeof(((IMAGEHLP_MODULEW64 *)0)->SizeOfStruct));
    printf("\"IMAGEHLP_MODULEW64.BaseOfImage.offset\":%zu,\"IMAGEHLP_MODULEW64.BaseOfImage.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, BaseOfImage), sizeof(((IMAGEHLP_MODULEW64 *)0)->BaseOfImage));
    printf("\"IMAGEHLP_MODULEW64.ImageSize.offset\":%zu,\"IMAGEHLP_MODULEW64.ImageSize.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, ImageSize), sizeof(((IMAGEHLP_MODULEW64 *)0)->ImageSize));
    printf("\"IMAGEHLP_MODULEW64.SymType.offset\":%zu,\"IMAGEHLP_MODULEW64.SymType.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, SymType), sizeof(((IMAGEHLP_MODULEW64 *)0)->SymType));
    printf("\"IMAGEHLP_MODULEW64.ModuleName.offset\":%zu,\"IMAGEHLP_MODULEW64.ModuleName.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, ModuleName), sizeof(((IMAGEHLP_MODULEW64 *)0)->ModuleName));
    printf("\"IMAGEHLP_MODULEW64.ImageName.offset\":%zu,\"IMAGEHLP_MODULEW64.ImageName.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, ImageName), sizeof(((IMAGEHLP_MODULEW64 *)0)->ImageName));
    printf("\"IMAGEHLP_MODULEW64.LoadedImageName.offset\":%zu,\"IMAGEHLP_MODULEW64.LoadedImageName.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, LoadedImageName), sizeof(((IMAGEHLP_MODULEW64 *)0)->LoadedImageName));
    printf("\"IMAGEHLP_MODULEW64.LoadedPdbName.offset\":%zu,\"IMAGEHLP_MODULEW64.LoadedPdbName.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, LoadedPdbName), sizeof(((IMAGEHLP_MODULEW64 *)0)->LoadedPdbName));
    printf("\"IMAGEHLP_MODULEW64.CVSig.offset\":%zu,\"IMAGEHLP_MODULEW64.CVSig.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, CVSig), sizeof(((IMAGEHLP_MODULEW64 *)0)->CVSig));
    printf("\"IMAGEHLP_MODULEW64.CVData.offset\":%zu,\"IMAGEHLP_MODULEW64.CVData.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, CVData), sizeof(((IMAGEHLP_MODULEW64 *)0)->CVData));
    printf("\"IMAGEHLP_MODULEW64.PdbSig.offset\":%zu,\"IMAGEHLP_MODULEW64.PdbSig.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, PdbSig), sizeof(((IMAGEHLP_MODULEW64 *)0)->PdbSig));
    printf("\"IMAGEHLP_MODULEW64.PdbSig70.offset\":%zu,\"IMAGEHLP_MODULEW64.PdbSig70.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, PdbSig70), sizeof(((IMAGEHLP_MODULEW64 *)0)->PdbSig70));
    printf("\"IMAGEHLP_MODULEW64.PdbAge.offset\":%zu,\"IMAGEHLP_MODULEW64.PdbAge.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, PdbAge), sizeof(((IMAGEHLP_MODULEW64 *)0)->PdbAge));
    printf("\"IMAGEHLP_MODULEW64.PdbUnmatched.offset\":%zu,\"IMAGEHLP_MODULEW64.PdbUnmatched.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, PdbUnmatched), sizeof(((IMAGEHLP_MODULEW64 *)0)->PdbUnmatched));
    printf("\"IMAGEHLP_MODULEW64.DbgUnmatched.offset\":%zu,\"IMAGEHLP_MODULEW64.DbgUnmatched.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, DbgUnmatched), sizeof(((IMAGEHLP_MODULEW64 *)0)->DbgUnmatched));
    printf("\"IMAGEHLP_MODULEW64.LineNumbers.offset\":%zu,\"IMAGEHLP_MODULEW64.LineNumbers.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, LineNumbers), sizeof(((IMAGEHLP_MODULEW64 *)0)->LineNumbers));
    printf("\"IMAGEHLP_MODULEW64.GlobalSymbols.offset\":%zu,\"IMAGEHLP_MODULEW64.GlobalSymbols.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, GlobalSymbols), sizeof(((IMAGEHLP_MODULEW64 *)0)->GlobalSymbols));
    printf("\"IMAGEHLP_MODULEW64.TypeInfo.offset\":%zu,\"IMAGEHLP_MODULEW64.TypeInfo.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, TypeInfo), sizeof(((IMAGEHLP_MODULEW64 *)0)->TypeInfo));
    printf("\"IMAGEHLP_MODULEW64.SourceIndexed.offset\":%zu,\"IMAGEHLP_MODULEW64.SourceIndexed.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, SourceIndexed), sizeof(((IMAGEHLP_MODULEW64 *)0)->SourceIndexed));
    printf("\"IMAGEHLP_MODULEW64.Publics.offset\":%zu,\"IMAGEHLP_MODULEW64.Publics.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, Publics), sizeof(((IMAGEHLP_MODULEW64 *)0)->Publics));
    printf("\"IMAGEHLP_MODULEW64.MachineType.offset\":%zu,\"IMAGEHLP_MODULEW64.MachineType.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, MachineType), sizeof(((IMAGEHLP_MODULEW64 *)0)->MachineType));
    printf("\"IMAGEHLP_MODULEW64.Reserved.offset\":%zu,\"IMAGEHLP_MODULEW64.Reserved.sizeof\":%zu,", offsetof(IMAGEHLP_MODULEW64, Reserved), sizeof(((IMAGEHLP_MODULEW64 *)0)->Reserved));
    printf("\"SYMSRV_INDEX_INFOW.sizeof\":%zu,", sizeof(SYMSRV_INDEX_INFOW));
    printf("\"SYMSRV_INDEX_INFOW.sizeofstruct.offset\":%zu,\"SYMSRV_INDEX_INFOW.sizeofstruct.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, sizeofstruct), sizeof(((SYMSRV_INDEX_INFOW *)0)->sizeofstruct));
    printf("\"SYMSRV_INDEX_INFOW.file.offset\":%zu,\"SYMSRV_INDEX_INFOW.file.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, file), sizeof(((SYMSRV_INDEX_INFOW *)0)->file));
    printf("\"SYMSRV_INDEX_INFOW.stripped.offset\":%zu,\"SYMSRV_INDEX_INFOW.stripped.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, stripped), sizeof(((SYMSRV_INDEX_INFOW *)0)->stripped));
    printf("\"SYMSRV_INDEX_INFOW.timestamp.offset\":%zu,\"SYMSRV_INDEX_INFOW.timestamp.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, timestamp), sizeof(((SYMSRV_INDEX_INFOW *)0)->timestamp));
    printf("\"SYMSRV_INDEX_INFOW.size.offset\":%zu,\"SYMSRV_INDEX_INFOW.size.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, size), sizeof(((SYMSRV_INDEX_INFOW *)0)->size));
    printf("\"SYMSRV_INDEX_INFOW.dbgfile.offset\":%zu,\"SYMSRV_INDEX_INFOW.dbgfile.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, dbgfile), sizeof(((SYMSRV_INDEX_INFOW *)0)->dbgfile));
    printf("\"SYMSRV_INDEX_INFOW.pdbfile.offset\":%zu,\"SYMSRV_INDEX_INFOW.pdbfile.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, pdbfile), sizeof(((SYMSRV_INDEX_INFOW *)0)->pdbfile));
    printf("\"SYMSRV_INDEX_INFOW.guid.offset\":%zu,\"SYMSRV_INDEX_INFOW.guid.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, guid), sizeof(((SYMSRV_INDEX_INFOW *)0)->guid));
    printf("\"SYMSRV_INDEX_INFOW.sig.offset\":%zu,\"SYMSRV_INDEX_INFOW.sig.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, sig), sizeof(((SYMSRV_INDEX_INFOW *)0)->sig));
    printf("\"SYMSRV_INDEX_INFOW.age.offset\":%zu,\"SYMSRV_INDEX_INFOW.age.sizeof\":%zu,", offsetof(SYMSRV_INDEX_INFOW, age), sizeof(((SYMSRV_INDEX_INFOW *)0)->age));
    printf("\"SYMBOL_INFOW.sizeof\":%zu,", sizeof(SYMBOL_INFOW));
    printf("\"SYMBOL_INFOW.SizeOfStruct.offset\":%zu,\"SYMBOL_INFOW.SizeOfStruct.sizeof\":%zu,", offsetof(SYMBOL_INFOW, SizeOfStruct), sizeof(((SYMBOL_INFOW *)0)->SizeOfStruct));
    printf("\"SYMBOL_INFOW.TypeIndex.offset\":%zu,\"SYMBOL_INFOW.TypeIndex.sizeof\":%zu,", offsetof(SYMBOL_INFOW, TypeIndex), sizeof(((SYMBOL_INFOW *)0)->TypeIndex));
    printf("\"SYMBOL_INFOW.Reserved.offset\":%zu,\"SYMBOL_INFOW.Reserved.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Reserved), sizeof(((SYMBOL_INFOW *)0)->Reserved));
    printf("\"SYMBOL_INFOW.Index.offset\":%zu,\"SYMBOL_INFOW.Index.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Index), sizeof(((SYMBOL_INFOW *)0)->Index));
    printf("\"SYMBOL_INFOW.Size.offset\":%zu,\"SYMBOL_INFOW.Size.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Size), sizeof(((SYMBOL_INFOW *)0)->Size));
    printf("\"SYMBOL_INFOW.ModBase.offset\":%zu,\"SYMBOL_INFOW.ModBase.sizeof\":%zu,", offsetof(SYMBOL_INFOW, ModBase), sizeof(((SYMBOL_INFOW *)0)->ModBase));
    printf("\"SYMBOL_INFOW.Flags.offset\":%zu,\"SYMBOL_INFOW.Flags.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Flags), sizeof(((SYMBOL_INFOW *)0)->Flags));
    printf("\"SYMBOL_INFOW.Value.offset\":%zu,\"SYMBOL_INFOW.Value.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Value), sizeof(((SYMBOL_INFOW *)0)->Value));
    printf("\"SYMBOL_INFOW.Address.offset\":%zu,\"SYMBOL_INFOW.Address.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Address), sizeof(((SYMBOL_INFOW *)0)->Address));
    printf("\"SYMBOL_INFOW.Register.offset\":%zu,\"SYMBOL_INFOW.Register.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Register), sizeof(((SYMBOL_INFOW *)0)->Register));
    printf("\"SYMBOL_INFOW.Scope.offset\":%zu,\"SYMBOL_INFOW.Scope.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Scope), sizeof(((SYMBOL_INFOW *)0)->Scope));
    printf("\"SYMBOL_INFOW.Tag.offset\":%zu,\"SYMBOL_INFOW.Tag.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Tag), sizeof(((SYMBOL_INFOW *)0)->Tag));
    printf("\"SYMBOL_INFOW.NameLen.offset\":%zu,\"SYMBOL_INFOW.NameLen.sizeof\":%zu,", offsetof(SYMBOL_INFOW, NameLen), sizeof(((SYMBOL_INFOW *)0)->NameLen));
    printf("\"SYMBOL_INFOW.MaxNameLen.offset\":%zu,\"SYMBOL_INFOW.MaxNameLen.sizeof\":%zu,", offsetof(SYMBOL_INFOW, MaxNameLen), sizeof(((SYMBOL_INFOW *)0)->MaxNameLen));
    printf("\"SYMBOL_INFOW.Name.offset\":%zu,\"SYMBOL_INFOW.Name.sizeof\":%zu,", offsetof(SYMBOL_INFOW, Name), sizeof(((SYMBOL_INFOW *)0)->Name));
    printf("\"MODLOAD_DATA.sizeof\":%zu,", sizeof(MODLOAD_DATA));
    printf("\"MODLOAD_DATA.ssize.offset\":%zu,\"MODLOAD_DATA.ssize.sizeof\":%zu,", offsetof(MODLOAD_DATA, ssize), sizeof(((MODLOAD_DATA *)0)->ssize));
    printf("\"MODLOAD_DATA.ssig.offset\":%zu,\"MODLOAD_DATA.ssig.sizeof\":%zu,", offsetof(MODLOAD_DATA, ssig), sizeof(((MODLOAD_DATA *)0)->ssig));
    printf("\"MODLOAD_DATA.data.offset\":%zu,\"MODLOAD_DATA.data.sizeof\":%zu,", offsetof(MODLOAD_DATA, data), sizeof(((MODLOAD_DATA *)0)->data));
    printf("\"MODLOAD_DATA.size.offset\":%zu,\"MODLOAD_DATA.size.sizeof\":%zu,", offsetof(MODLOAD_DATA, size), sizeof(((MODLOAD_DATA *)0)->size));
    printf("\"MODLOAD_DATA.flags.offset\":%zu,\"MODLOAD_DATA.flags.sizeof\":%zu,", offsetof(MODLOAD_DATA, flags), sizeof(((MODLOAD_DATA *)0)->flags));
    printf("\"MODLOAD_PDBGUID_PDBAGE.sizeof\":%zu,", sizeof(MODLOAD_PDBGUID_PDBAGE));
    printf("\"MODLOAD_PDBGUID_PDBAGE.PdbGuid.offset\":%zu,\"MODLOAD_PDBGUID_PDBAGE.PdbGuid.sizeof\":%zu,", offsetof(MODLOAD_PDBGUID_PDBAGE, PdbGuid), sizeof(((MODLOAD_PDBGUID_PDBAGE *)0)->PdbGuid));
    printf("\"MODLOAD_PDBGUID_PDBAGE.PdbAge.offset\":%zu,\"MODLOAD_PDBGUID_PDBAGE.PdbAge.sizeof\":%zu,", offsetof(MODLOAD_PDBGUID_PDBAGE, PdbAge), sizeof(((MODLOAD_PDBGUID_PDBAGE *)0)->PdbAge));
    printf("\"end\":0}\n");
    return 0;
}
