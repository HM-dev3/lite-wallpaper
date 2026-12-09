cmake_minimum_required(VERSION 3.22)
project(litewallqml VERSION 2.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Core Gui Quick Qml OpenGL)
find_package(PkgConfig REQUIRED)
pkg_check_modules(MPV REQUIRED IMPORTED_TARGET mpv)

add_library(litewallqml SHARED
    mpv_item.h
    mpv_item.cpp
    bridge.h
    bridge.cpp
    plugin.h
    plugin.cpp
)

target_link_libraries(litewallqml PRIVATE
    Qt6::Core
    Qt6::Gui
    Qt6::Quick
    Qt6::Qml
    Qt6::OpenGL
    PkgConfig::MPV
)

target_compile_options(litewallqml PRIVATE -Wall -Wextra -Wpedantic)

configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/qmldir"
    "${CMAKE_CURRENT_BINARY_DIR}/qmldir"
    COPYONLY
)

set(_local_qml_dir "${CMAKE_CURRENT_BINARY_DIR}/qml/com/hasib/litewallpaper")
add_custom_command(TARGET litewallqml POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${_local_qml_dir}"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "$<TARGET_FILE:litewallqml>" "${_local_qml_dir}/"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${CMAKE_CURRENT_SOURCE_DIR}/qmldir" "${_local_qml_dir}/"
)

if(NOT DEFINED LITEWALL_QML_INSTALL_DIR)
    find_program(QMAKE6_EXE NAMES qmake6 qmake-qt6 qmake)
    if(QMAKE6_EXE)
        execute_process(
            COMMAND "${QMAKE6_EXE}" -query QT_INSTALL_QML
            OUTPUT_VARIABLE _qt_qml_dir
            OUTPUT_STRIP_TRAILING_WHITESPACE
        )
        set(LITEWALL_QML_INSTALL_DIR "${_qt_qml_dir}")
    else()
        set(LITEWALL_QML_INSTALL_DIR "lib/qt6/qml")
    endif()
endif()

install(TARGETS litewallqml
    LIBRARY DESTINATION "${LITEWALL_QML_INSTALL_DIR}/com/hasib/litewallpaper"
)
install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/qmldir"
    DESTINATION "${LITEWALL_QML_INSTALL_DIR}/com/hasib/litewallpaper"
)
